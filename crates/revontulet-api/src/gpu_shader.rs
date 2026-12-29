//! `GpuShader`: the part of a filter that runs on the GPU.

use std::sync::Arc;

/// A small program that the GPU runs for every sample of a picture. It is
/// written in [WGSL](https://www.w3.org/TR/WGSL/) and has a function `pixel`
/// that makes one sample:
///
/// ```wgsl
/// fn pixel(at: vec2<i32>) -> f32 {
///     return 0.5 * (source(at) + source(at + vec2(1, 0)));
/// }
/// ```
///
/// Everything it works with is declared by name here and becomes a function
/// there:
///
/// | Declared | In the shader |
/// |---|---|
/// | [`source("a")`](Self::source) | `a(at: vec2<i32>) -> f32`, `a_size() -> vec2<i32>` |
/// | [`vector_source("a")`](Self::vector_source) | `a(at: vec2<i32>) -> vec4<f32>`, `a_size() -> vec2<i32>` |
/// | [`number("a")`](Self::number) | `a() -> f32` |
/// | [`table("a")`](Self::table) | `a(index: i32) -> f32`, `a_length() -> i32` |
/// | always | `target_size() -> vec2<i32>` |
///
/// - Samples of integer formats are read as their numbers, such as 0 to 255.
///   When written they are rounded and held to the format's range.
/// - Beyond the edges of a source the last sample repeats. A table does the
///   same.
/// - `pixel` returns `vec4<f32>` when the target is a
///   [`vector_scratch`](crate::GpuWork::vector_scratch).
/// - `pixel` may be called for samples right of the target, whose results are
///   dropped.
/// - Constants that never change belong in the text, as `const`: the GPU's
///   compiler makes use of them. `format!` can put a filter's settings there.
/// - Names starting with `revontulet` are taken.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GpuShader {
    // Shared by all passes of all frames.
    pub(crate) declared: Arc<Declared>,
}

/// What a shader consists of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Declared {
    /// The WGSL text.
    pub text: String,
    /// The pictures it reads.
    pub sources: Vec<DeclaredSource>,
    /// The names of its numbers.
    pub numbers: Vec<String>,
    /// The names of its tables.
    pub tables: Vec<String>,
}

/// A picture that a shader reads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeclaredSource {
    /// Its name in the shader.
    pub name: String,
    /// Whether each sample is four floats.
    pub is_vector: bool,
}

impl GpuShader {
    /// A shader from its text. It is compiled when it first runs, and mistakes
    /// are reported then, as [`Error::Gpu`](crate::Error::Gpu).
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            declared: Arc::new(Declared {
                text: text.into(),
                sources: Vec::new(),
                numbers: Vec::new(),
                tables: Vec::new(),
            }),
        }
    }

    /// Declares a picture to read: a plane, or a
    /// [`scratch`](crate::GpuWork::scratch) picture. There can be 14 sources of
    /// both kinds.
    #[must_use]
    pub fn source(self, name: &str) -> Self {
        self.with_source(name, false)
    }

    /// Declares a [`vector_scratch`](crate::GpuWork::vector_scratch) to read.
    #[must_use]
    pub fn vector_source(self, name: &str) -> Self {
        self.with_source(name, true)
    }

    /// Declares a number that each pass gives a value.
    #[must_use]
    pub fn number(mut self, name: &str) -> Self {
        Arc::make_mut(&mut self.declared)
            .numbers
            .push(name.to_owned());
        self
    }

    /// Declares a list of numbers that each pass gives.
    #[must_use]
    pub fn table(mut self, name: &str) -> Self {
        Arc::make_mut(&mut self.declared)
            .tables
            .push(name.to_owned());
        self
    }

    fn with_source(mut self, name: &str, is_vector: bool) -> Self {
        Arc::make_mut(&mut self.declared)
            .sources
            .push(DeclaredSource {
                name: name.to_owned(),
                is_vector,
            });
        self
    }
}
