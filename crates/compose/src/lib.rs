//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod effect;
pub mod gfx;
pub mod glass;
pub mod liquid_gpu;

pub mod orb;
pub mod painter;
pub mod parts;
pub mod play;
pub mod reading;
pub mod thumbs;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Liquid, Pane, Shape};
pub use orb::{Orb, Sky};
pub use painter::{Align, Bitmap, Painter, Step, TextStyle};
pub use thumbs::Thumbs;
