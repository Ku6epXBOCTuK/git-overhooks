async fn first() {
    let Some(project) = resolve().await else {
        return Err(Error::NotFound);
    };
    let _write = caller.write(&project)?;
    let tail = 1;
}

async fn second() {
    let tail = 1;
}
