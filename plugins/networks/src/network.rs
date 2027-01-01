//! Networks: what they do step by step.

pub(crate) mod artcnn;
mod builder;
pub(crate) mod dpir;
pub(crate) mod ffdnet;
mod layer;
mod run;

pub(crate) use builder::Reason;
pub(crate) use layer::Bend;
pub(crate) use layer::FOUR;
pub(crate) use layer::Kind;
pub(crate) use layer::Layer;
pub(crate) use layer::Network;
pub(crate) use layer::Packing;
pub(crate) use run::held;
