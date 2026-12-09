use std::path::{Path, PathBuf};

pub const SCHEME: &str = "iron-sheets";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLink {
    pub root: String,
    pub path: String,
    pub line: Option<u32>,
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    NotALink,
    NoRoot,
    NoPath,
    BadPath,
    BadLine,
    BadEncoding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unresolved {
    NoRoot(String),
    NoFile(PathBuf),
}

pub fn is_app_link(s: &str) -> bool {
    let s = s.trim_start();
    s.len() > SCHEME.len()
        && s.is_char_boundary(SCHEME.len() + 1)
        && s[..SCHEME.len() + 1].eq_ignore_ascii_case("iron-sheets:")
}

pub const OPEN_ARG: &str = "--open-link";

pub fn link_argument(args: &[String]) -> Option<Result<&str, String>> {
    if args.first().map(String::as_str) != Some(OPEN_ARG) {
        return None;
    }
    Some(match &args[1..] {
        [l] if is_app_link(l) => Ok(l.as_str()),
        _ => Err(format!(
            "{OPEN_ARG} takes exactly one iron-sheets:// link and nothing else"
        )),
    })
}

impl AppLink {
    pub fn parse(s: &str) -> Result<AppLink, LinkError> {
        let s = s.trim();
        if !is_app_link(s) {
            return Err(LinkError::NotALink);
        }
        let rest = &s[SCHEME.len() + 1..];
        let (rest, frag) = rest.split_once('#').map_or((rest, None), |(a, b)| (a, Some(b)));
        let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
        if !place.trim_end_matches('/').eq_ignore_ascii_case("//open") {
            return Err(LinkError::NotALink);
        }
        let (mut root, mut path, mut line) = (None, None, None);
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = decode(v)?;
            match k {
                "root" => root = Some(v),
                "path" => path = Some(v),
                "line" => {
                    line = Some(
                        v.parse::<u32>()
                            .ok()
                            .filter(|&n| n >= 1)
                            .ok_or(LinkError::BadLine)?,
                    )
                }
                _ => {}
            }
        }
        let root = root.filter(|r| !r.is_empty()).ok_or(LinkError::NoRoot)?;
        if root.contains(['/', '\\', '\0']) || root == "." || root == ".." {
            return Err(LinkError::NoRoot);
        }
        let path = path.filter(|p| !p.is_empty()).ok_or(LinkError::NoPath)?;
        if !safe_rel(&path) {
            return Err(LinkError::BadPath);
        }
        let heading = frag.map(decode).transpose()?.filter(|h| !h.is_empty());
        Ok(AppLink {
            root,
            path,
            line,
            heading,
        })
    }

    pub fn to_url(&self) -> String {
        let mut s = format!(
            "{SCHEME}://open?root={}&path={}",
            encode(&self.root, false),
            encode(&self.path, true)
        );
        if let Some(l) = self.line {
            s.push_str(&format!("&line={l}"));
        }
        if let Some(h) = &self.heading {
            s.push('#');
            s.push_str(&encode(h, false));
        }
        s
    }

    pub fn for_file(roots: &[PathBuf], file: &Path) -> Option<AppLink> {
        let (root, rel) = roots
            .iter()
            .filter_map(|r| file.strip_prefix(r).ok().map(|rel| (r, rel)))
            .max_by_key(|(r, _)| r.components().count())?;
        let name = root.file_name()?.to_str()?.to_string();
        let parts: Option<Vec<&str>> = rel
            .components()
            .map(|c| match c {
                std::path::Component::Normal(n) => n.to_str(),
                _ => None,
            })
            .collect();
        let path = parts?.join("/");
        safe_rel(&path).then_some(AppLink {
            root: name,
            path,
            line: None,
            heading: None,
        })
    }

    pub fn resolve(&self, roots: &[PathBuf]) -> Result<PathBuf, Unresolved> {
        let named: Vec<&PathBuf> = roots
            .iter()
            .filter(|r| r.file_name().is_some_and(|n| n == self.root.as_str()))
            .collect();
        let Some(first) = named.first() else {
            return Err(Unresolved::NoRoot(self.root.clone()));
        };
        let inside = |r: &&PathBuf| {
            let p = self.join(r);
            (safe_rel(&self.path) && p.starts_with(r)).then_some(p)
        };
        named
            .iter()
            .filter_map(inside)
            .find(|p| p.is_file())
            .ok_or_else(|| Unresolved::NoFile(self.join(first)))
    }

    fn join(&self, root: &Path) -> PathBuf {
        self.path.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
    }
}

fn safe_rel(path: &str) -> bool {
    !path.contains(['\\', '\0']) && path.split('/').all(safe_segment)
}

fn safe_segment(seg: &str) -> bool {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let stem = seg.split('.').next().unwrap_or(seg).trim_end();
    let numbered = |p: &str| {
        stem.len() == 4
            && stem[..3].eq_ignore_ascii_case(p)
            && stem.as_bytes()[3].is_ascii_digit()
    };
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.contains(':')
        && !seg.ends_with(['.', ' '])
        && !DEVICES.iter().any(|d| stem.eq_ignore_ascii_case(d))
        && !numbered("COM")
        && !numbered("LPT")
}

fn encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn decode(s: &str) -> Result<String, LinkError> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = s.get(i + 1..i + 3).ok_or(LinkError::BadEncoding)?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| LinkError::BadEncoding)?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| LinkError::BadEncoding)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(root: &str, path: &str, line: Option<u32>, heading: Option<&str>) -> AppLink {
        AppLink {
            root: root.into(),
            path: path.into(),
            line,
            heading: heading.map(Into::into),
        }
    }

    #[test]
    fn links_round_trip_with_encoding() {
        let cases = [
            link("Notes", "a.md", None, None),
            link("My Notes", "Sub dir/Über & 100%.md", Some(12), None),
            link("n", "x/y/z.typ", None, Some("Heading One #2")),
            link("ä+b", "c?d=e&f#g.md", Some(1), Some("x/y")),
        ];
        for l in cases {
            let url = l.to_url();
            assert!(url.is_ascii() && !url.contains(' '), "{url}");
            assert_eq!(AppLink::parse(&url), Ok(l), "{url}");
        }
        assert_eq!(
            link("My Notes", "Sub dir/Über.md", Some(3), Some("A b")).to_url(),
            "iron-sheets://open?root=My%20Notes&path=Sub%20dir/%C3%9Cber.md&line=3#A%20b"
        );
    }

    #[test]
    fn parsing_is_lenient_on_form_and_strict_on_paths() {
        assert_eq!(
            AppLink::parse(" IRON-SHEETS://open/?path=a.md&root=R&x=1 "),
            Ok(link("R", "a.md", None, None))
        );
        assert!(is_app_link("iron-sheets://open?root=a&path=b"));
        assert!(!is_app_link("iron-sheets"));
        assert!(!is_app_link("https://x.org"));
        for (bad, why) in [
            ("https://x.org", LinkError::NotALink),
            ("iron-sheets://delete?root=R&path=a.md", LinkError::NotALink),
            ("iron-sheets://open?path=a.md", LinkError::NoRoot),
            ("iron-sheets://open?root=a%2Fb&path=a.md", LinkError::NoRoot),
            ("iron-sheets://open?root=..&path=a.md", LinkError::NoRoot),
            ("iron-sheets://open?root=R", LinkError::NoPath),
            ("iron-sheets://open?root=R&path=../x.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=a/%2E%2E/b.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=/etc/passwd", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=C:/x.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=a%5Cb.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=a//b.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=x/C:Users/v/secret.txt", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=x/C%3AUsers/v.txt", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=a.md:stream", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=x/CON", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=com1", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=d/NUL.txt", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=Lpt9.md/x.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=aux.tar.gz", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=x./a.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=x%20/a.md", LinkError::BadPath),
            ("iron-sheets://open?root=R&path=a.md&line=0", LinkError::BadLine),
            ("iron-sheets://open?root=R&path=a.md&line=x", LinkError::BadLine),
            ("iron-sheets://open?root=R&path=a%ZZ.md", LinkError::BadEncoding),
            ("iron-sheets://open?root=R&path=a%FF.md", LinkError::BadEncoding),
            ("iron-sheets://open?root=R&path=a.md#%E", LinkError::BadEncoding),
        ] {
            assert_eq!(AppLink::parse(bad), Err(why), "{bad}");
        }
    }

    #[test]
    fn a_registered_launch_takes_one_link_and_no_options() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let link = "iron-sheets://open?root=R&path=a.md";
        assert_eq!(link_argument(&a(&["notes", "--settings"])), None);
        assert_eq!(link_argument(&a(&[])), None);
        assert_eq!(link_argument(&a(&["--open-link", link])), Some(Ok(link)));
        for bad in [
            &["--open-link"][..],
            &["--open-link", link, "--screenshot", "/tmp/x.png"],
            &["--open-link", "--workspace", link],
            &["--open-link", r"\\server\share"],
            &["--open-link", "https://x.org"],
            &["--open-link", link, link],
        ] {
            assert!(matches!(link_argument(&a(bad)), Some(Err(_))), "{bad:?}");
        }
    }

    #[test]
    fn names_that_only_look_like_devices_are_fine() {
        for ok in ["console.md", "x/COM10.md", "com.md", "nul-notes/a.md", "a.b/c d.md"] {
            assert!(safe_rel(ok), "{ok}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_joined_path_never_leaves_its_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Notes");
        std::fs::create_dir_all(&root).unwrap();
        let evil = AppLink {
            root: "Notes".into(),
            path: "x/C:Windows/win.ini".into(),
            line: None,
            heading: None,
        };
        assert!(!evil.join(&root).starts_with(&root), "the join escapes");
        assert!(evil.resolve(&[root]).is_err(), "resolve refuses it");
    }

    #[test]
    fn links_are_made_for_and_resolved_in_workspace_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let mine = tmp.path().join("me").join("Notes");
        let theirs = tmp.path().join("other").join("Notes");
        let other = tmp.path().join("me").join("Work");
        for r in [&mine, &theirs, &other] {
            std::fs::create_dir_all(r.join("sub dir")).unwrap();
        }
        let file = mine.join("sub dir").join("Plan.md");
        std::fs::write(&file, "x").unwrap();
        std::fs::write(theirs.join("sub dir").join("Plan.md"), "x").unwrap();
        let roots = vec![other.clone(), mine.clone()];
        let l = AppLink::for_file(&roots, &file).unwrap();
        assert_eq!(l, link("Notes", "sub dir/Plan.md", None, None));
        assert_eq!(l.resolve(&roots), Ok(file.clone()));
        assert_eq!(
            l.resolve(std::slice::from_ref(&theirs)),
            Ok(theirs.join("sub dir").join("Plan.md")),
            "the same structure elsewhere opens the same note"
        );
        assert_eq!(
            l.resolve(&[other]),
            Err(Unresolved::NoRoot("Notes".into()))
        );
        let folder = link("Notes", "sub dir", None, None);
        assert_eq!(
            folder.resolve(&roots),
            Err(Unresolved::NoFile(mine.join("sub dir"))),
            "a folder is not a note"
        );
        let gone = link("Notes", "sub dir/Gone.md", None, None);
        assert_eq!(
            gone.resolve(&roots),
            Err(Unresolved::NoFile(mine.join("sub dir").join("Gone.md")))
        );
        let empty = tmp.path().join("third").join("Notes");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(
            l.resolve(&[empty, theirs.clone()]),
            Ok(theirs.join("sub dir").join("Plan.md")),
            "two roots with the same name: the one that has the file"
        );
        assert_eq!(AppLink::for_file(&roots, &tmp.path().join("x.md")), None);
        let nested = mine.join("sub dir");
        assert_eq!(
            AppLink::for_file(&[mine, nested], &file).map(|l| l.root),
            Some("sub dir".into()),
            "the innermost root"
        );
    }
}
