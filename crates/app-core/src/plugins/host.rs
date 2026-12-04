use super::abi::{self, Answer, Event, HostError, HostReq, MAX_MSG, Reply};
use iron_sheets_core::plugins::{MAX_WASM, Manifest};
use std::fmt;
use std::io::Read;
use wasmi::{
    Caller, Config, Engine, Extern, ExternType, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode, TypedFunc,
};

pub const FUEL_PER_CALL: u64 = 190_000_000;
pub const MEMORY_LIMIT: usize = 64 << 20;
pub const TABLE_LIMIT: usize = 100_000;
pub const HOST_REQ_FUEL: u64 = 10_000;

pub trait Host: Send {
    fn request(&mut self, req: HostReq) -> Result<Answer, HostError>;
}

pub struct NoHost;

impl Host for NoHost {
    fn request(&mut self, _req: HostReq) -> Result<Answer, HostError> {
        Err(HostError::Unavailable)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure(pub String);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn fail(msg: impl Into<String>) -> Failure {
    Failure(msg.into())
}

struct Ctx {
    pending: Vec<u8>,
    out: Option<Vec<u8>>,
    limits: StoreLimits,
    host: Box<dyn Host>,
}

pub struct Plugin {
    store: Store<Ctx>,
    iron_call: TypedFunc<i32, i32>,
    failed: Option<Failure>,
}

impl Plugin {
    pub fn load(manifest: &Manifest, host: Box<dyn Host>) -> Result<Self, Failure> {
        let path = manifest.wasm_path();
        let mut wasm = Vec::new();
        std::fs::File::open(&path)
            .and_then(|f| {
                if f.metadata()?.is_file() {
                    f.take(MAX_WASM + 1).read_to_end(&mut wasm)
                } else {
                    Err(std::io::Error::other("not a regular file"))
                }
            })
            .map_err(|e| fail(format!("{}: {e}", manifest.wasm)))?;
        Self::new(&wasm, host)
    }

    pub fn new(wasm: &[u8], host: Box<dyn Host>) -> Result<Self, Failure> {
        if wasm.len() as u64 > MAX_WASM {
            return Err(fail(format!(
                "module is over the {} MB limit",
                MAX_WASM >> 20
            )));
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm)
            .map_err(|e| fail(format!("not a valid WebAssembly module: {e}")))?;
        if let Some(i) = module
            .imports()
            .find(|i| !provided(i.module(), i.name(), i.ty()))
        {
            return Err(fail(format!(
                "imports {}.{}, which iron sheets does not provide (only iron.args, iron.reply and iron.host)",
                i.module(),
                i.name()
            )));
        }
        if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
            return Err(fail("does not export its memory as \"memory\""));
        }
        let mut linker = Linker::<Ctx>::new(&engine);
        linker
            .func_wrap("iron", "args", args)
            .and_then(|l| l.func_wrap("iron", "reply", reply))
            .and_then(|l| l.func_wrap("iron", "host", host_req))
            .map_err(|e| fail(e.to_string()))?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY_LIMIT)
            .memories(1)
            .tables(1)
            .table_elements(TABLE_LIMIT)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let ctx = Ctx {
            pending: Vec::new(),
            out: None,
            limits,
            host,
        };
        let mut store = Store::new(&engine, ctx);
        store.limiter(|c| &mut c.limits);
        store
            .set_fuel(FUEL_PER_CALL)
            .map_err(|e| fail(e.to_string()))?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| fail(describe(&e)))?;
        let iron_call = instance
            .get_typed_func::<i32, i32>(&store, "iron_call")
            .map_err(|_| fail("does not export iron_call(i32) -> i32"))?;
        Ok(Self {
            store,
            iron_call,
            failed: None,
        })
    }

    pub fn failed(&self) -> bool {
        self.failed.is_some()
    }

    pub fn call(&mut self, event: &Event) -> Result<Reply, Failure> {
        if let Some(f) = &self.failed {
            return Err(f.clone());
        }
        let bytes =
            serde_json::to_vec(event).map_err(|e| fail(format!("event not encodable: {e}")))?;
        if bytes.len() > MAX_MSG {
            return Err(fail(format!(
                "event of {} bytes is over the 1 MB limit",
                bytes.len()
            )));
        }
        let len = bytes.len() as i32;
        let ctx = self.store.data_mut();
        ctx.pending = bytes;
        ctx.out = None;
        let result = self
            .store
            .set_fuel(FUEL_PER_CALL)
            .and_then(|()| self.iron_call.call(&mut self.store, len));
        let ctx = self.store.data_mut();
        ctx.pending = Vec::new();
        let out = ctx.out.take();
        let reply = match (result, out) {
            (Err(e), _) => Err(describe(&e)),
            (Ok(0), Some(out)) => abi::decode_reply(&out, event),
            (Ok(0), None) => Err("returned without a reply".to_string()),
            (Ok(code), _) => Err(format!("returned error code {code}")),
        };
        reply.map_err(|msg| {
            let f = Failure(msg);
            self.failed = Some(f.clone());
            f
        })
    }
}

fn provided(module: &str, name: &str, ty: &ExternType) -> bool {
    use wasmi::ValType::I32;
    let want: (&[_], &[_]) = match (module, name) {
        ("iron", "args") => (&[I32], &[]),
        ("iron", "reply") => (&[I32, I32], &[]),
        ("iron", "host") => (&[I32, I32], &[I32]),
        _ => return false,
    };
    ty.func().is_some_and(|f| (f.params(), f.results()) == want)
}

fn describe(e: &wasmi::Error) -> String {
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => "out of fuel".to_string(),
        Some(TrapCode::GrowthOperationLimited) => format!(
            "out of memory (limits: {} MB, {TABLE_LIMIT} table entries)",
            MEMORY_LIMIT >> 20
        ),
        _ => e.to_string(),
    }
}

fn memory(caller: &Caller<'_, Ctx>) -> Result<Memory, wasmi::Error> {
    caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmi::Error::new("plugin has no memory export"))
}

fn out_of_bounds(what: &str, ptr: u32, len: usize) -> wasmi::Error {
    wasmi::Error::new(format!(
        "{what}: {len} bytes at {ptr:#x} are outside the plugin's memory"
    ))
}

fn charge(caller: &mut Caller<'_, Ctx>, n: u64) -> Result<(), wasmi::Error> {
    let fuel = caller.get_fuel()?;
    if fuel < n {
        return Err(TrapCode::OutOfFuel.into());
    }
    caller.set_fuel(fuel - n)
}

fn args(mut caller: Caller<'_, Ctx>, ptr: u32) -> Result<(), wasmi::Error> {
    let n = caller.data().pending.len() as u64;
    charge(&mut caller, n)?;
    let mem = memory(&caller)?;
    let (data, ctx) = mem.data_and_store_mut(&mut caller);
    let len = ctx.pending.len();
    data.get_mut(ptr as usize..)
        .and_then(|d| d.get_mut(..len))
        .ok_or_else(|| out_of_bounds("args", ptr, len))?
        .copy_from_slice(&ctx.pending);
    Ok(())
}

fn read(caller: &Caller<'_, Ctx>, what: &str, ptr: u32, len: u32) -> Result<Vec<u8>, wasmi::Error> {
    let len = len as usize;
    let mem = memory(caller)?;
    mem.data(caller)
        .get(ptr as usize..)
        .and_then(|d| d.get(..len))
        .map(<[u8]>::to_vec)
        .ok_or_else(|| out_of_bounds(what, ptr, len))
}

fn reply(mut caller: Caller<'_, Ctx>, ptr: u32, len: u32) -> Result<(), wasmi::Error> {
    if len as usize > MAX_MSG {
        return Err(wasmi::Error::new(format!(
            "reply of {len} bytes is over the 1 MB limit"
        )));
    }
    charge(&mut caller, u64::from(len))?;
    let bytes = read(&caller, "reply", ptr, len)?;
    caller.data_mut().out = Some(bytes);
    Ok(())
}

fn host_req(mut caller: Caller<'_, Ctx>, ptr: u32, len: u32) -> Result<i32, wasmi::Error> {
    charge(&mut caller, HOST_REQ_FUEL + u64::from(len))?;
    if len as usize > MAX_MSG {
        return Ok(HostError::TooLarge.code());
    }
    let req = match abi::decode_req(&read(&caller, "host", ptr, len)?) {
        Ok(req) => req,
        Err(e) => return Ok(e.code()),
    };
    let cap = req.answer_cap();
    let answer = match caller.data_mut().host.request(req) {
        Ok(a) => a,
        Err(e) => return Ok(e.code()),
    };
    match serde_json::to_vec(&answer) {
        Ok(bytes) if bytes.len() <= cap => {
            charge(&mut caller, bytes.len() as u64)?;
            let n = bytes.len() as i32;
            caller.data_mut().pending = bytes;
            Ok(n)
        }
        Ok(_) => Ok(HostError::TooLarge.code()),
        Err(_) => Ok(HostError::Unavailable.code()),
    }
}
