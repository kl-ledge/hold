//! Remote sources (spec `2026-12-23-hold-sources-distantes-design.md`, plan
//! `2026-12-26-hold-sources-distantes.md`, PR 2, « le socle »): what Hold knows of a connection
//! without speaking to any server. The four kinds and what each allows ([`kind`]), the stable
//! identifier of a connection ([`id`]), where a remote folder is ([`location`]) and how its
//! address is written and read ([`address`]), the saved connections of `settings.json`
//! ([`connection`], [`book`]), its saved bastions ([`bastion`]) and the store of their secrets
//! ([`secret`]).
//!
//! Only the kinds of [`kind::OFFERED_KINDS`] are recognised and shown (SMB, SFTP, FTP and S3);
//! each view PR adds its kind.

pub mod address;
pub mod bastion;
pub mod book;
pub mod certificate;
pub mod component;
pub mod connection;
pub mod folders;
pub mod id;
pub mod kind;
pub mod location;
pub mod profiles;
pub mod proxy_command;
pub mod route;
pub mod secret;
pub mod session;
pub mod ssh_config;
pub mod windows;

pub use address::{Address, AddressError, Authority};
pub use bastion::{Bastion, BastionId, Bastions};
pub use book::{Book, BookError};
pub use component::{AllInstalled, ComponentView, Components};
pub use connection::{Connection, ConnectionSettings, Field, FieldError, FtpTls, SERVER_MAX};
pub use folders::{Folders, Moved};
pub use id::ConnectionId;
pub use kind::{OFFERED_KINDS, RemoteKind};
pub use location::RemoteLocation;
pub use proxy_command::ProxyCommand;
pub use route::{Hop, jump_of, program_to, route};
pub use secret::{MemoryStore, Secret, SecretSlot, SecretStore, StoreError};
pub use session::{Dates, Health, LOST_TRIES, ProxyFault, Refusal, SessionState};
pub use windows::{MemoryUses, ServerUse, WindowsUses};
