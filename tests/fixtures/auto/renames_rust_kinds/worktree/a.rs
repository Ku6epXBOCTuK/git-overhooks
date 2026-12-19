struct Record {
    new_field: u32,
}

fn new_function(new_param: Record) -> u32 {
    let new_local = new_param.new_field;
    new_local + 1
}
