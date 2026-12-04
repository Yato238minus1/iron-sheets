fn main() {
    let mut md = String::new();
    for l in two_face::acknowledgement::listing().for_syntaxes() {
        l.write_md(&mut md);
    }
    print!("{md}");
}
