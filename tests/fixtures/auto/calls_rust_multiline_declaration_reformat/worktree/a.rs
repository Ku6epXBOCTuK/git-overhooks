fn main() {
    let config = Config::from_lookup(DataDir::new(".").unwrap(), |_| None).expect("config");
}
