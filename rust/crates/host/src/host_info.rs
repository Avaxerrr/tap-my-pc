#[derive(Clone)]
pub struct Info {
    pub name: String,
    pub version: String,
    pub fixture: bool,
}
impl Info {
    pub fn fixture() -> Self {
        Self {
            name: "Rust migration fixture".into(),
            version: "rust-migration-fixture".into(),
            fixture: true,
        }
    }
    pub fn candidate() -> Self {
        Self {
            name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "TapMyPC".into()),
            version: env!("TAPMYPC_PRODUCT_VERSION").into(),
            fixture: false,
        }
    }
}
