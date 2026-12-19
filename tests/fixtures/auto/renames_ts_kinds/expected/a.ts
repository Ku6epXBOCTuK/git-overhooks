interface NewShape {
    new_field: string;
}

function new_function(value: NewShape) {
    return value.new_field;
}

function caller() {
    return new_function(item);
}
