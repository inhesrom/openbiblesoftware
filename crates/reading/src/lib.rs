//! The reading core without egui (ADR 0021): a Resource opened as one document, the reading
//! view over it (virtualized blocks, heights, scrolling, jumps, the Current location),
//! selection, Annotation Marks, interlinear lines, the layout workers, the Page tone
//! palettes, the Note margin's layout, Find in Resource, Visual filters, the reference
//! queries, the chrome's design tokens in plain points and colours, the system's Reduce
//! motion setting and the documents the bench reads. The desktop's `obs-ui-egui` paints it;
//! the Mobile app shares it.
//!
//! Layer L5: no egui, eframe, winit, rfd or GPUI (see `docs/dev/reading-core.md`).

pub mod bench;
pub mod doc;
pub mod filters;
pub mod find;
pub mod heights;
pub mod interlinear;
pub mod marks;
pub mod motion;
pub mod note_margin;
pub mod palette;
pub mod reading_tokens;
pub mod references;
pub mod selection;
pub mod tokens;
pub mod view;
pub mod workers;

pub use doc::{DocBlock, ReadingDoc};
pub use heights::HeightIndex;
pub use interlinear::InterlinearSource;
pub use marks::{HighlightLooks, Mark, MarkKind, marks_for};
pub use palette::{ContrastShort, StylePaint, TonePalette, contrast};
pub use selection::{
    DocPos, Granularity, Selection, copy_text, range_rects, selected_text, selection_rects, word_at,
};
pub use view::{Frame, FrameBlock, FrameStats, ReadingView, SYNC_BUDGET, VisibleBlock};
pub use workers::{LayoutClient, SnippetCache, lay_out, set_layout_slowdown};

/// What a worker calls once a result it found is ready to draw: the UI asks for a new frame.
pub type Repaint = std::sync::Arc<dyn Fn() + Send + Sync>;
