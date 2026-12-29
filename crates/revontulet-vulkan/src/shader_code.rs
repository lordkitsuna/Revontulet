//! `ShaderCode`: a compute shader, checked and translated for Vulkan.

use naga::AddressSpace;
use naga::ArraySize;
use naga::Module;
use naga::StorageAccess;
use naga::TypeInner;
use naga::back::spv;
use naga::front::wgsl;
use naga::proc::BoundsCheckPolicies;
use naga::proc::BoundsCheckPolicy;
use naga::valid::Capabilities;
use naga::valid::ValidationFlags;
use naga::valid::Validator;

/// How many pieces of memory one shader may use.
pub const MAX_BINDINGS: usize = 16;

/// Every Vulkan device runs groups of this size and count.
const MAX_GROUP_SIZE: [u32; 3] = [128, 128, 64];
const MAX_GROUP_INVOCATIONS: u32 = 128;

/// A compute shader that can only reach the memory bound to it.
pub(crate) struct ShaderCode {
    /// SPIR-V.
    pub(crate) words: Vec<u32>,
    pub(crate) entry_point: String,
    /// Bytes of one array element of each binding, from binding 0 on. All are
    /// in group 0. What is bound has to have room for one element: the bounds
    /// checks do not work for an empty array.
    pub(crate) element_sizes: Vec<usize>,
}

impl ShaderCode {
    /// Checks and translates WGSL. It must have one compute entry point.
    /// Binding 0 is the memory that it writes, the others are only read. Each
    /// is an array without a fixed length: indexes beyond the end of what is
    /// bound are moved inside.
    ///
    /// Fails with the place and the reason.
    pub(crate) fn compile(source: &str) -> Result<Self, String> {
        let module = wgsl::parse_str(source).map_err(|error| error.emit_to_string(source))?;
        // No capabilities: they would need device features that are not on.
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .map_err(|error| error.emit_to_string(source))?;
        let element_sizes = check_bindings(&module)?;
        let entry_point = check_entry_point(&module)?;
        let options = spv::Options {
            lang_version: (1, 3),
            // This keeps the numbers in the shader, which were checked above.
            fake_missing_bindings: true,
            // naga does without everything else, which would need features of
            // the device that are not on.
            capabilities: Some([spv::Capability::Shader].into_iter().collect()),
            bounds_check_policies: BoundsCheckPolicies {
                index: BoundsCheckPolicy::Restrict,
                buffer: BoundsCheckPolicy::Restrict,
                image_load: BoundsCheckPolicy::Restrict,
                ..Default::default()
            },
            ..Default::default()
        };
        let words =
            spv::write_vec(&module, &info, &options, None).map_err(|error| error.to_string())?;
        Ok(Self {
            words,
            entry_point,
            element_sizes,
        })
    }
}

/// The bounds checks trust the declarations, so these have to match what
/// `ComputeQueue` binds. Returns the size of an element of each.
fn check_bindings(module: &Module) -> Result<Vec<usize>, String> {
    let mut sizes = [None; MAX_BINDINGS];
    for (_, variable) in module.global_variables.iter() {
        let name = variable.name.as_deref().unwrap_or("a variable");
        let access = match variable.space {
            AddressSpace::Private => continue,
            AddressSpace::Storage { access } => access,
            _ => return Err(format!("{name}: only private and storage variables work")),
        };
        let place = variable
            .binding
            .filter(|binding| binding.group == 0)
            .and_then(|binding| usize::try_from(binding.binding).ok())
            .filter(|&place| place < MAX_BINDINGS)
            .ok_or_else(|| format!("{name}: its binding is not in group 0, 0 to 15"))?;
        let wanted = if place == 0 {
            StorageAccess::LOAD | StorageAccess::STORE
        } else {
            StorageAccess::LOAD
        };
        if access != wanted {
            return Err(format!(
                "{name}: binding 0 has to be read_write, and all others read"
            ));
        }
        let TypeInner::Array {
            size: ArraySize::Dynamic,
            stride,
            ..
        } = module.types[variable.ty].inner
        else {
            return Err(format!("{name}: it is not an array without a length"));
        };
        let size = usize::try_from(stride).map_err(|error| error.to_string())?;
        if sizes[place].replace(size).is_some() {
            return Err(format!("{name}: binding {place} is used twice"));
        }
    }
    let count = sizes.iter().flatten().count();
    let in_order: Vec<usize> = sizes.iter().map_while(|size| *size).collect();
    if count == 0 || in_order.len() != count {
        return Err("the bindings do not count up from 0".to_owned());
    }
    Ok(in_order)
}

fn check_entry_point(module: &Module) -> Result<String, String> {
    let [entry_point] = module.entry_points.as_slice() else {
        return Err("it does not have exactly one entry point".to_owned());
    };
    if entry_point.stage != naga::ShaderStage::Compute {
        return Err("it is not a compute shader".to_owned());
    }
    if !module.overrides.is_empty() {
        return Err("override constants do not work, use const".to_owned());
    }
    let size = entry_point.workgroup_size;
    let is_small = size
        .iter()
        .zip(MAX_GROUP_SIZE)
        .all(|(&size, limit)| size <= limit);
    if !is_small || size.iter().product::<u32>() > MAX_GROUP_INVOCATIONS {
        return Err(format!("its workgroups are too large: {size:?}"));
    }
    Ok(entry_point.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "@group(0) @binding(0) var<storage, read_write> target: array<u32>;";
    const MAIN: &str = "@compute @workgroup_size(8, 8) fn main() { output[0] = 1u; }";

    fn failure(source: &str) -> String {
        match ShaderCode::compile(source) {
            Ok(_) => panic!("this should not compile: {source}"),
            Err(reason) => reason,
        }
    }

    #[test]
    fn a_sound_shader_compiles() {
        let source = "
            @group(0) @binding(0) var<storage, read_write> output: array<u32>;
            @group(0) @binding(1) var<storage, read> numbers: array<f32>;
            @compute @workgroup_size(8, 8)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {
                output[id.x] = u32(numbers[id.y]);
            }";
        let code = ShaderCode::compile(source).expect("it is sound");
        assert_eq!(code.element_sizes, [4, 4]);
        assert_eq!(code.entry_point, "main");
        assert_eq!(code.words[0], 0x0723_0203, "SPIR-V starts with this");
    }

    /// The instructions for this need a feature that is not on.
    #[test]
    fn only_basic_capabilities_are_used() {
        const OP_CAPABILITY: u32 = 17;
        const SHADER: u32 = 1;
        let source = "
            @group(0) @binding(0) var<storage, read_write> output: array<vec4<u32>>;
            @compute @workgroup_size(8, 8)
            fn main(@builtin(global_invocation_id) id: vec3<u32>) {
                output[id.x] = vec4(dot4U8Packed(id.x, id.y));
            }";
        let code = ShaderCode::compile(source).expect("it is sound");
        assert_eq!(code.element_sizes, [16]);
        // After five words of header, each instruction starts with its length
        // and its number.
        let mut at = 5;
        while at < code.words.len() {
            let (length, number) = (code.words[at] >> 16, code.words[at] & 0xFFFF);
            if number == OP_CAPABILITY {
                assert_eq!(code.words[at + 1], SHADER, "a capability");
            }
            at += usize::try_from(length).expect("a short instruction");
        }
    }

    #[test]
    fn errors_name_the_line() {
        let reason = failure("\n\nfn broken() -> f32 { return 1u; }");
        assert!(reason.contains(":3:"), "{reason}");
    }

    #[test]
    fn memory_that_nobody_binds_is_turned_down() {
        let output = "@group(0) @binding(0) var<storage, read_write> output: array<u32>;";
        for (extra, expected) in [
            (
                "@group(0) @binding(1) var<uniform> extra: vec4<f32>;",
                "only private",
            ),
            (
                "@group(0) @binding(1) var<storage, read> extra: array<u32, 64>;",
                "without a length",
            ),
            (
                "@group(0) @binding(1) var<storage, read_write> extra: array<u32>;",
                "all others read",
            ),
            (
                "@group(0) @binding(2) var<storage, read> extra: array<u32>;",
                "count up",
            ),
            (
                "@group(0) @binding(0) var<storage, read_write> extra: array<u32>;",
                "used twice",
            ),
            (
                "@group(1) @binding(1) var<storage, read> extra: array<u32>;",
                "group 0",
            ),
            (
                "@group(0) @binding(99) var<storage, read> extra: array<u32>;",
                "group 0",
            ),
            ("var<workgroup> extra: array<u32, 64>;", "only private"),
            ("override extra: u32 = 1u;", "override"),
            (
                "@compute @workgroup_size(1) fn extra() {}",
                "one entry point",
            ),
        ] {
            let reason = failure(&format!("{output}{extra}{MAIN}"));
            assert!(reason.contains(expected), "{extra}: {reason}");
        }
        let large = MAIN.replace("8, 8", "64, 64");
        assert!(
            failure(&format!("{output}{large}")).contains("too large"),
            "64 x 64"
        );
        assert!(!failure(HEAD).is_empty(), "there is no entry point");
    }
}
