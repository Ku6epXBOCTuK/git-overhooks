#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub struct Health {
    pub ok: bool,
    pub app: &'static str,
}

let tail = 1;
