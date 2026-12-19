fn extensions() -> Vec<&'static str> {
    let mut result = Vec::new();
    for extension in crate::ascii::js_ts_extensions() {
        result.push(extension);
    }
    result
}
