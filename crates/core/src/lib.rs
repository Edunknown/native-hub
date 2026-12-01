//! Núcleo de NATIVE HUB.
//!
//! Lógica de dominio sin dependencia de Tauri, para poder probarla con `cargo test`.
//! Fase 2: catálogo (Catalog Manager) y base de datos SQLite.
//! Fase 3: Release Manager (releases en vivo) y Repository Scanner (cola de revisión).
//! Fase 4: Download Manager (descargas oficiales, reanudables, con SHA-256).
//! Fase 5: Installation Manager, adaptadores declarativos y Game File Validator.
//! Fase 6: Update Manager (actualizar sin perder partidas, con copia y deshacer).
//! Fase 7: sincronización con Recompendium y escáner de GitLab (siempre vía cola de revisión).
//! Catálogo servido desde GitHub (remote): se descarga, se valida y se importa si es más nuevo.
//! Linux / Steam Deck: build nativa de Linux si existe (platform); si no, la de Windows con Proton.
//! Importar: registrar en la biblioteca un proyecto que ya estaba instalado en otra carpeta.
//! Añadir a mano: un repositorio de GitHub que no está en el catálogo, con sus comprobaciones.
//! Mods: mods de Recompendium; se descargan de su release oficial si la recompilación base está instalada.
//! Portadas: image_id de IGDB en el catálogo, imagen descargada de images.igdb.com y cacheada.

pub mod catalog;
pub mod cover;
pub mod db;
pub mod download;
pub mod error;
pub mod http;
pub mod i18n;
pub mod import;
pub mod install;
pub mod launch;
pub mod link;
pub mod manual;
pub mod mods;
pub mod saves;
pub mod platform;
pub mod proton;
pub mod query;
pub mod releases;
pub mod remote;
pub mod scanner;
pub mod steam;
pub mod sync;
pub mod text;
pub mod time;
pub mod update;

pub use error::{Error, Result};
