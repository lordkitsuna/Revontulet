# Writing a plugin

A plugin is a Rust library that adds filters to `Clip`. It depends on
`revontulet-api` alone. `plugins/sharpen` is a small one to look at.

```toml
[dependencies]
revontulet-api = { git = "https://github.com/lordkitsuna/Revontulet" }

[dev-dependencies]
revontulet-testkit = { git = "https://github.com/lordkitsuna/Revontulet" }
```

## A filter

This one mixes each frame with the next one. It works on the CPU and on the GPU,
and the code below is all of it, with a test. The tests of this repository compile and run it.

```rust
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::Plugin;
use revontulet_api::PluginStep;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::StepSetting;

const NAME: &str = "mix_with_next";

/// What scripts import.
pub trait MixExt: Sized {
    /// Mixes each frame with the next one. `share` is how much of that, from 0 to 1.
    ///
    /// # Errors
    /// If `share` is something else, or the clip is not in floats.
    fn mix_with_next(self, share: f32) -> Result<Clip>;
}

impl MixExt for Clip {
    fn mix_with_next(self, share: f32) -> Result<Clip> {
        if !(0.0..=1.0).contains(&share) {
            let reason = format!("it is {share}, but must be from 0 to 1");
            return Err(Error::invalid_argument(NAME, "share", reason));
        }
        let output = self.info().clone();
        if output.sample != SampleFormat::F32 {
            return Err(Error::unsupported_sample(NAME, output.sample));
        }
        let text = "
            fn pixel(at: vec2<i32>) -> f32 {
                return mix(current(at), next(at), share());
            }";
        let shader = GpuShader::new(text)
            .source("current")
            .source("next")
            .number("share");
        let filter = Mix { output, share, shader };
        Ok(Clip::from_filter(vec![self], filter))
    }
}

struct Mix {
    output: ClipInfo,
    share: f32,
    shader: GpuShader,
}

impl Filter for Mix {
    fn name(&self) -> &str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    // Input 0 is the first clip given to `from_filter`. After the last frame,
    // `frame_clamped` takes the last one again.
    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        requests.frame_clamped(0, n, 1);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        let next = inputs.get_clamped(0, n, 1)?;
        // It has the properties of `current`, such as its colours and its time.
        let mut made = context.new_frame_like(current);
        for plane in 0..made.shape().layout.plane_count() {
            let rows = current.rows::<f32>(plane)?.zip(next.rows::<f32>(plane)?);
            for (made, (current, next)) in made.rows_mut::<f32>(plane)?.zip(rows) {
                for (made, (current, next)) in made.iter_mut().zip(current.iter().zip(next)) {
                    *made = current * (1.0 - self.share) + next * self.share;
                }
            }
        }
        Ok(made.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Mix {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        let next = inputs.get_clamped(0, n, 1)?;
        let mut work = GpuWork::new(current.properties().clone());
        for plane in 0..current.shape().layout.plane_count() {
            // In the order in which the shader declares them.
            let pass = GpuPass::new(&self.shader, &GpuWork::output(plane))
                .read(&current.plane(plane))
                .read(&next.plane(plane))
                .number(self.share);
            work.run(pass);
        }
        Ok(work)
    }
}

/// The step for workflow files, `mix.mix_with_next`.
pub fn plugin() -> Plugin {
    let about = "How much of the next frame.";
    let step = PluginStep::new(NAME, "Mixes each frame with the next one.", |clip, values| {
        clip.mix_with_next(values.number("share")? as f32)
    })
    .setting(StepSetting::number("share", about, 0.0..=1.0).default_to(0.5));
    Plugin::new("mix").step(step)
}

// Usually in `tests/`, under `#[test]`.
fn both_ways_give_the_same() {
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;

    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv420, 32, 16);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let properties = FrameProperties::default();
    let clip = revontulet_testkit::painted_clip(info, properties, |at| at.frame as f32);
    let mixed = clip.clone().mix_with_next(0.25).expect("valid settings");
    let frame = revontulet_testkit::render_frame(&mixed, 1).expect("it renders");
    let row = frame.rows::<f32>(0).expect("floats").next().expect("a row");
    assert_eq!(row[0], 1.25, "a quarter of the way from 1 to 2");
    revontulet_testkit::check_gpu(&mixed, 1e-6);
    assert!(clip.mix_with_next(1.5).is_err(), "a share above 1");
    plugin().check().expect("the step is described well");
}

// Only so that this page can be run.
fn main() {
    both_ways_give_the_same();
}
```

## Steps in workflow files

`plugin()` above is what lets people use the filter without programming. It says how
files name the step, what each setting is for, what it takes, and its default. From that
come the help, the form on the page in the browser, and the messages about mistakes:

```text
open film.mkv
convert bits=float
mix.mix_with_next share=0.25
convert bits=10 range=limited
save out.mkv
```

Plugins are compiled into the program that runs the files. So whoever wants to use some
makes a small program of their own, once, and it does all that `revontulet` does:

```sh
cargo new my-revontulet
cd my-revontulet
cargo add --git https://github.com/lordkitsuna/Revontulet revontulet-workflow
cargo add --git https://github.com/somebody/mix
```

```rust,ignore
// src/main.rs
use std::process::ExitCode;

fn main() -> ExitCode {
    revontulet_workflow::run_program(&[mix::plugin()])
}
```

`cargo install --path .` then installs it, and `my-revontulet steps` lists the new step
too. `revontulet_web::run_program` is the same for the page in the browser.

- A step is named after its plugin, so names never clash with others.
- A setting is needed unless it has `default_to` or is `optional`. Files can give those that
  are needed without their names.
- The limits are checked before the step is called. What they cannot say, such as
  that a number has to be odd, is an error of the filter, as above.
- `StepSetting::clip` takes a second clip, and `StepSetting::file` a file. Open that file
  only: the page in the browser lets people use some folders and no others.
- `moves_frames` is for a step that puts frames in another order.
- Renaming a step or a setting breaks the files of others.
- The plugin and the program need the same `revontulet-api`. If Cargo says that two
  versions of it are in use, `cargo update` or a newer version of the plugin helps.

## What a filter has to keep to

- **The same frame, always.** The engine asks for frames in any order, several at
  once, and may ask again. Nothing may depend on what was asked before. Random
  numbers come from the frame's number and a seed.
- **Ask for what is used.** `render` and `plan` only get the frames that `request`
  named. `request_more` is for filters that have to see a frame first. On a GPU
  they only see its properties there, and no samples.
- **No threads, caches or files.** The engine runs many frames at once and keeps
  those that are needed again.
- **The same on both ways.** The GPU may be off by a rounding step. `check_gpu`
  compares both, and does nothing on a computer without a GPU.
- **Long work in parts.** Drivers stop a program whose work keeps the GPU busy for
  seconds. If a shader reads hundreds of samples or numbers for each sample it
  makes, say so with `GpuPass::reads_per_sample`, and the engine cuts the pass
  into parts. The result stays the same.
- **Read once what many samples need.** Where neighbours read much of the same,
  as in a matrix product, `GpuShader::block` lets a shader make several samples at
  a time, and `GpuShader::matrix_source` reads four vectors at once. With both,
  neural networks took half the time. Compile times grow with the text, so loops
  are better than writing out every case.
- **Errors, not guesses.** A filter that needs to know the range or the colours
  refuses a frame that does not state them. Properties come with each frame, so
  that is found out when rendering. All else is checked when the filter is made.
- **Another size changes the pixels.** A filter that scales the picture calls
  `FrameProperties::scale_pixels`, as pixels may not be square.
- **Fields are two moments.** A filter that mixes rows refuses a frame whose
  `field_order` says that it is interlaced.
- **A panic is caught** and becomes an error that names the filter, but is a bug.

Decision 0014 has what the filters here agreed on besides, such as what floats
stand for.

## So that it can grow

- Settings are a struct with `Default`, `Clone` and `Debug`, marked
  `#[non_exhaustive]`. A new setting then breaks no script.
- Give the trait a hidden parent that only `Clip` has, as in `sealed.rs` of
  `plugins/sharpen`. A new filter then breaks nothing either.
- Do not use `revontulet_api::internals`. It is not part of the API, and changes
  without notice.
- Shaders are WGSL as the `naga` crate reads it. Errors in them only show when
  they first run, so every path through a shader needs a test on a GPU.
