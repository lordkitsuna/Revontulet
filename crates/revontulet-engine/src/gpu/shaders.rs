//! `Shaders`: the compiled shaders of one render.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use revontulet_api::FrameShape;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::PicturePlace;
use revontulet_api::internals::ScratchShape;
use revontulet_vulkan::ComputeShader;
use revontulet_vulkan::MAX_BINDINGS;
use revontulet_vulkan::VideoDevice;

use crate::gpu::failure::failed;
use crate::gpu::failure::wrong;
use crate::gpu::picture::Picture;
use crate::gpu::picture::SampleKind;
use crate::gpu::shader_text;

/// Compiled shaders kept for one render. Only a filter that writes a new text
/// for every frame gets here.
const MAX_SHADERS: usize = 1000;

/// How many samples a shader can make at a time.
const MOST_BLOCK: usize = 16;

const ANOTHER_FAILED: &str = "the work of another thread panicked";

pub(crate) struct Shaders {
    device: Arc<VideoDevice>,
    known: Mutex<HashMap<ShaderKey, Arc<Entry>>>,
}

/// Locked while compiling. Whoever wants the same shader has to wait anyway, and nobody else does.
/// `None` before that, and if it failed.
type Entry = Mutex<Option<Arc<ComputeShader>>>;

/// What a compiled shader depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ShaderKey {
    shader: GpuShader,
    target: SampleKind,
    sources: Vec<SampleKind>,
}

impl Shaders {
    pub(crate) fn new(device: &Arc<VideoDevice>) -> Self {
        Self {
            device: Arc::clone(device),
            known: Mutex::default(),
        }
    }

    /// The shader of each pass, for an output frame of `shape`. Compiles those that are new.
    pub(crate) fn of_passes(
        &self,
        shape: FrameShape,
        scratch: &[ScratchShape],
        passes: &[GpuPass],
    ) -> Result<Vec<Arc<ComputeShader>>> {
        let keys = passes.iter().map(|pass| key(shape, scratch, pass));
        keys.map(|key| self.compiled(key?)).collect()
    }

    fn compiled(&self, key: ShaderKey) -> Result<Arc<ComputeShader>> {
        let entry = self.entry(&key)?;
        let mut shader = entry.lock().map_err(|_| wrong(ANOTHER_FAILED))?;
        if let Some(shader) = &*shader {
            return Ok(Arc::clone(shader));
        }
        let text =
            shader_text::complete(internals::declared(&key.shader), key.target, &key.sources);
        let compiled =
            ComputeShader::compile(&self.device, &text).map_err(|error| failed(&error))?;
        Ok(Arc::clone(shader.insert(Arc::new(compiled))))
    }

    fn entry(&self, key: &ShaderKey) -> Result<Arc<Entry>> {
        let mut known = self.known.lock().map_err(|_| wrong(ANOTHER_FAILED))?;
        if let Some(entry) = known.get(key) {
            return Ok(Arc::clone(entry));
        }
        if known.len() >= MAX_SHADERS {
            known.clear();
        }
        let entry = Arc::default();
        known.insert(key.clone(), Arc::clone(&entry));
        Ok(entry)
    }
}

/// What the shader of `pass` depends on. Fails if the pass does not give what it declares.
fn key(shape: FrameShape, scratch: &[ScratchShape], pass: &GpuPass) -> Result<ShaderKey> {
    let shader = internals::shader(pass);
    let declared = internals::declared(shader);
    let kind = |place: &PicturePlace, missing: &str| match place {
        PicturePlace::Input { frame, .. } => Ok(SampleKind::of(frame.shape().sample)),
        PicturePlace::Output(_) => Ok(SampleKind::of(shape.sample)),
        PicturePlace::Scratch(number) => {
            let shape = scratch.get(*number).ok_or_else(|| wrong(missing))?;
            // A wrong size is easier to understand than what its shader may lack.
            Picture::scratch_size(shape)?;
            Ok(SampleKind::of_scratch(shape))
        }
    };
    let mut sources = Vec::new();
    for place in internals::sources(pass) {
        sources.push(kind(place, "a pass reads a picture that does not exist")?);
    }
    // The target and the numbers take two.
    if sources.len() + 2 > MAX_BINDINGS {
        let most = MAX_BINDINGS - 2;
        return Err(wrong(format!("a shader can have {most} sources at most")));
    }
    let (numbers, tables) = (internals::numbers(pass), internals::tables(pass));
    for (what, given, wanted) in [
        ("sources", sources.len(), declared.sources.len()),
        ("numbers", numbers.len(), declared.numbers.len()),
        ("tables", tables.len(), declared.tables.len()),
    ] {
        if given != wanted {
            return Err(wrong(format!(
                "a pass gives {given} {what}, but its shader declares {wanted}"
            )));
        }
    }
    for (source, declared) in sources.iter().zip(&declared.sources) {
        if declared.is_vector != (*source == SampleKind::Vector) {
            let name = &declared.name;
            return Err(wrong(format!(
                "the picture for {name} has the wrong number of floats"
            )));
        }
    }
    let missing = "a pass writes a picture that does not exist";
    let target = kind(internals::target(pass), missing)?;
    if let Some([width, height]) = declared.block {
        let count = width.checked_mul(height);
        if !count.is_some_and(|count| (1..=MOST_BLOCK).contains(&count)) {
            return Err(wrong(format!(
                "a shader makes blocks of {width}x{height}, but they can have 1 to {MOST_BLOCK} samples"
            )));
        }
        if !matches!(target, SampleKind::Float | SampleKind::Vector) {
            return Err(wrong("only pictures of floats can be made in blocks"));
        }
    }
    Ok(ShaderKey {
        shader: shader.clone(),
        target,
        sources: sources.into_iter().map(SampleKind::as_read).collect(),
    })
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameProperties;
    use revontulet_api::GpuWork;
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;
    use revontulet_vulkan::ComputeQueue;

    use super::*;

    fn of_text(shaders: &Shaders, text: &str) -> Result<Arc<ComputeShader>> {
        let mut work = GpuWork::new(FrameProperties::default());
        work.run(GpuPass::new(&GpuShader::new(text), &GpuWork::output(0)));
        let work = internals::work_parts(work);
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8);
        let mut found = shaders.of_passes(shape, &work.scratch, &work.passes)?;
        Ok(found.remove(0))
    }

    #[test]
    fn threads_share_what_one_compiled() {
        let queue = match ComputeQueue::shared() {
            Ok(queue) => queue,
            Err(error) => {
                let is_required = std::env::var_os("REVONTULET_REQUIRE_GPU").is_some();
                assert!(!is_required, "there is no GPU: {error}");
                return;
            }
        };
        let shaders = Shaders::new(queue.device());
        let text = |value: usize| format!("fn pixel(at: vec2<i32>) -> f32 {{ return {value}.0; }}");
        let all = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|thread| {
                    let (shaders, text) = (&shaders, &text);
                    scope.spawn(move || {
                        // An error stays with its own shader.
                        let wrong = of_text(shaders, "fn pixel(");
                        assert!(wrong.is_err(), "it is no shader");
                        of_text(shaders, &text(thread % 2)).expect("it is sound")
                    })
                })
                .collect();
            let threads = threads.into_iter();
            threads
                .map(|thread| thread.join().expect("no thread panics"))
                .collect::<Vec<_>>()
        });
        for (thread, shader) in all.iter().enumerate() {
            let is_same = [0, 1].map(|other| Arc::ptr_eq(shader, &all[other]));
            assert_eq!(
                is_same,
                [thread % 2 == 0, thread % 2 == 1],
                "thread {thread}"
            );
        }
    }
}
