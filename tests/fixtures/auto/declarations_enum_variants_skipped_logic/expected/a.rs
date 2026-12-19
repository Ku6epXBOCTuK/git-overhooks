#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    List,
    Add {
        username: String,
        admin: bool,
    },
    Reset {
        username: String,
    },
}

let tail = 1;
