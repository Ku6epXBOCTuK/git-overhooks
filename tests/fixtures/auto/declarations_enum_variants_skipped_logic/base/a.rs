#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    List,
    Add { username: String },
    Reset { username: String },
}

let tail = 1;
