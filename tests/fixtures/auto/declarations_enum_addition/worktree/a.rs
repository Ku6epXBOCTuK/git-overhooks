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
    Grant {
        username: String,
        project_id: String,
        role: String,
    },
    Revoke {
        username: String,
        project_id: String,
    },
    SetRole {
        username: String,
        admin: bool,
    },
}

let tail = 1;
