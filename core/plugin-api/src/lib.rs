//! The plugin interface as types: what a plugin package declares, what it may do, what it hears
//! and what it shows, with no engine, no game and no I/O in it.
//!
//! **Depends on** `pyreal-primitives` alone. **Used by** the plugin host (`pyreal-plugin-host`),
//! the script engine (`pyreal-plugin-lua`), the plugin window renderer (`pyreal-plugin-ui`) and the
//! products that load plugins.
//!
//! **Must never** depend on another crate of this workspace, or on anything that does I/O, draws or
//! reaches a platform (`cargo xtask seams`, `seam: plugin-api deps`). The spec in
//! `docs/plugins/` is written against these types: a change here is a change to the spec.
//!
//! [`manifest`] is `plugin.toml` as data, [`permission`] and [`capability`] what a plugin may do
//! and what a host offers, [`policy`] what a world allows, [`bots`] its gate for automation
//! features, [`event`] what a plugin hears, [`combat`] the fights' typed events, [`ui`]
//! the declared UI tree and [`layout`] how every host lays it out, [`pace`] how fast automation
//! may act, [`value`] the plain values
//! that cross between a plugin and its host (and the JSON a store keeps them in), [`engine`] the
//! boundary a script engine implements, [`audit`] the answer to a server's plugin audit and
//! [`version`] the API version rule. [`log_cat`] names the parts of the client's own automation
//! log, which plugins don't see.

#![forbid(unsafe_code)]

pub mod audit;
pub mod bots;
pub mod capability;
pub mod checked;
pub mod combat;
pub mod draw;
pub mod engine;
pub mod event;
pub mod features;
pub mod game;
pub mod layout;
pub mod log_cat;
pub mod manifest;
pub mod pace;
pub mod permission;
pub mod policy;
pub mod schema;
pub mod slots;
pub mod ui;
pub mod value;
pub mod version;

pub use bots::{
    gate, published_rule, tell_gate, BotFeature, BotPolicy, BotRule, Gate, GateContext, Reason,
    TellFeature,
};
pub use capability::{Backing, HostCapability};
pub use combat::{AttackKind, CombatEvent, DamageType, Height, Side};
pub use engine::{
    CallError, HostCalls, Limits, ScriptEngine, ScriptError, ScriptErrorKind, ScriptInstance,
    VmClock,
};
pub use event::Event;
pub use features::{feature_name, ClientFeature, CLIENT_FEATURES};
pub use game::Game;
pub use log_cat::{LogCat, TraceLevel, TraceLevels};
pub use manifest::{Context, Manifest, ManifestError, PluginId};
pub use permission::{AutoDomain, Availability, Permission};
pub use policy::{DomainRule, FeatureRule, PolicyOrigin, PolicySource, WorldPolicy};
pub use ui::{NodeKind, UiError, UiNode};
pub use value::Value;
pub use version::ApiVersion;
