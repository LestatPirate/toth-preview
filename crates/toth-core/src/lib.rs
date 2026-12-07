// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Núcleo do Toth: modelo do documento e pacote `.capture`.
//!
//! Tradução para Rust do `CaptureCore` da app macOS (Swift). O formato dos ficheiros é o mesmo:
//! uma captura gravada por uma versão abre na outra.

pub mod area_mask;
pub mod audio;
pub mod container;
pub mod edit;
pub mod error;
pub mod geometry;
pub mod inpaint;
pub mod model;
pub mod package;
pub mod recording;
pub mod scroll;
mod shape_ops;
pub mod timeline;
pub mod videoedit;
pub mod videofx;
pub mod zip;

pub use container::{CaptureContainer, Kind};
pub use edit::{AlignEdge, EditOp, EditSession, NewItem};
pub use error::CoreError;
pub use geometry::{Point, Rect};
pub use model::{
    Align, Annotation, CaptureDocument, ImageFrame, ListStyle, Shape, StepFormat, Style,
    TextFormat, VAlign, WorkArea,
};
pub use uuid::Uuid;
