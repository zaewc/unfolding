//! External integrations will implement domain ports in their respective issues.

pub mod account_deletion;
pub mod ai;
pub mod analysis;
pub mod commit_source;
pub mod connection_states;
pub mod consent_store;
pub mod credential_cipher;
pub mod credential_store;
pub mod db;
pub mod document_parse_store;
pub mod document_store;
pub mod github_disconnect;
pub mod github_installation_token;
pub mod github_integrations;
pub mod github_oauth;
pub mod github_repositories;
pub mod github_user_access;
pub mod identities;
pub mod installation_events;
pub mod installation_reconcile;
pub mod jobs;
pub mod pdf_parser;
pub mod projects;
pub mod review_overrides;
pub mod sessions;
pub mod webhooks;
