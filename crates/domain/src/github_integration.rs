//! Installation metadata is separate from a service user's verified link.

#[derive(Clone, Copy)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }
}

#[derive(Clone, Copy)]
pub enum AccountType {
    User,
    Organization,
}

impl AccountType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::Organization => "Organization",
        }
    }
}

#[derive(Clone, Copy)]
pub enum RepositorySelection {
    All,
    Selected,
}

impl RepositorySelection {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Selected => "selected",
        }
    }
}

/// An unverified observation. Neither this record nor its ID grants access.
pub struct Installation {
    pub app_id: i64,
    pub environment: Environment,
    pub installation_id: i64,
    pub account_id: i64,
    pub account_type: AccountType,
    pub repository_selection: RepositorySelection,
    pub contents_read: bool,
    pub metadata_read: bool,
}
