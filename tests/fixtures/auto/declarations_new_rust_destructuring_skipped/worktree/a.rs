fn run() {
    let Some(project) = resolve().await else {
        return Err(Error::NotFound);
    };
    let tail = 1;
}
