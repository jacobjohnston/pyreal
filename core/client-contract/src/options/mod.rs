//! Shared preference values, registration defaults and choice tables.
//!
//! Runtime configuration and host adapters read this store directly. The interface's option pages
//! bind to the same values; their widgets and drafts stay in the interface crate.

pub mod auto_quality;
pub mod background;
pub mod bloom;
pub mod chat_alert_sound;
pub mod cloud_detail;
pub mod config;
pub mod depth_mapping;
pub mod distant_landmarks;
pub mod draw_distance;
pub mod dynamic_resolution;
pub mod effects_method;
pub mod face_detail;
pub mod fidelity;
pub mod fog_density;
pub mod god_rays;
pub mod grass_height;
pub mod ground_coloring;
pub mod landscape;
pub mod landscape_smoothing;
pub mod light_distance;
pub mod names;
pub mod object_detail;
pub mod performance;
pub mod pointer_fence;
pub mod portal_style;
pub mod preferences;
pub mod render_scale;
pub mod shadow_distance;
pub mod sheet;
pub mod sound_style;
pub mod store;
pub mod ui_effects;
pub mod upscaler;
pub mod water_detail;
pub mod weather_sound;
pub mod wide_view;
