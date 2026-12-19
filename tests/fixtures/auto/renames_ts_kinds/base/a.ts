interface OldShape {
    old_field: string;
}

function old_function(value: OldShape) {
    return value.old_field;
}

function caller() {
    return old_function(item);
}
