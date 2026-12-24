//! Live host network state. Only the local database contains observers' state.
mod backend;
mod history;
mod interfaces;
mod model;
mod monitor;
mod netplan;
#[cfg(target_os = "linux")]
mod nm;
mod routes;
mod service;
#[cfg(debug_assertions)]
mod simulation;
#[cfg(test)]
mod tests;

pub(crate) use history::{History, initialize};
pub(crate) use interfaces::{NET, Overview, interface_kind};
#[cfg(target_os = "linux")]
use model::Security;
pub(crate) use model::{AccessPoint, Action, Device};
use model::{Backend, Saved, Wifi};
pub(crate) use service::Network;
