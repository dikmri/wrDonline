//! wrD Online のサーバーのロジック。`World` は通信と切り離してあるので、
//! クライアントの一人用モードもこのクレートをそのまま使う。

pub mod world;
pub use world::{FileStore, NoStore, Store, World};
