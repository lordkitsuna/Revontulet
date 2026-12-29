//! `ComputeShader`: a shader that is ready to run.

use std::ffi::CString;
use std::sync::Arc;

use vulkanalia::vk;
use vulkanalia::vk::Handle;

use crate::gpu_error::GpuError;
use crate::shader_code::ShaderCode;
use crate::vulkan::video_device::VideoDevice;

/// A compute shader that is ready to run on one device.
pub struct ComputeShader {
    device: Arc<VideoDevice>,
    element_sizes: Vec<usize>,
    set_layout: vk::DescriptorSetLayout,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl ComputeShader {
    /// Compiles WGSL. It has one compute entry point. Binding 0 of group 0 is
    /// the memory it writes, and bindings from 1 on are only read. All are
    /// arrays without a fixed length.
    ///
    /// # Errors
    /// [`GpuError::Shader`] says where the shader is wrong. Otherwise a Vulkan
    /// call failed.
    pub fn compile(device: &Arc<VideoDevice>, source: &str) -> Result<Self, GpuError> {
        let mut code = ShaderCode::compile(source).map_err(GpuError::Shader)?;
        let mut this = Self {
            device: Arc::clone(device),
            element_sizes: std::mem::take(&mut code.element_sizes),
            set_layout: vk::DescriptorSetLayout::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
        };
        this.create_layouts()?;
        this.create_pipeline(&code)?;
        Ok(this)
    }

    fn create_layouts(&mut self) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        let mut bindings = Vec::with_capacity(self.binding_count());
        for number in 0..self.binding_count() {
            let number = u32::try_from(number).expect("at most 16 bindings");
            bindings.push(
                vk::DescriptorSetLayoutBinding::builder()
                    .binding(number)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
            );
        }
        let info = vk::DescriptorSetLayoutCreateInfo::builder().bindings(&bindings);
        let raw = self.device.device();
        // SAFETY: `info` and the bindings live for the call.
        self.set_layout = unsafe { raw.create_descriptor_set_layout(&info, None) }
            .map_err(|code| self.device.error("vkCreateDescriptorSetLayout", code))?;
        let set_layouts = [self.set_layout];
        let info = vk::PipelineLayoutCreateInfo::builder().set_layouts(&set_layouts);
        // SAFETY: the set layout was just made on this device.
        self.pipeline_layout = unsafe { raw.create_pipeline_layout(&info, None) }
            .map_err(|code| self.device.error("vkCreatePipelineLayout", code))?;
        Ok(())
    }

    fn create_pipeline(&mut self, code: &ShaderCode) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        let entry_point = CString::new(code.entry_point.as_str())
            .map_err(|error| GpuError::Shader(error.to_string()))?;
        let info = vk::ShaderModuleCreateInfo::builder()
            .code_size(size_of_val(code.words.as_slice()))
            .code(&code.words);
        let raw = self.device.device();
        // SAFETY: naga made valid SPIR-V that needs no optional feature: `ShaderCode`
        // allows it only the capability that every device has.
        let module = unsafe { raw.create_shader_module(&info, None) }
            .map_err(|code| self.device.error("vkCreateShaderModule", code))?;
        let stage = vk::PipelineShaderStageCreateInfo::builder()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(entry_point.as_bytes_with_nul());
        let info = vk::ComputePipelineCreateInfo::builder()
            .stage(stage)
            .layout(self.pipeline_layout);
        // SAFETY: the module has this entry point, and `ShaderCode` checked
        // that the layout holds every binding it uses.
        let created =
            unsafe { raw.create_compute_pipelines(vk::PipelineCache::null(), &[info], None) };
        // SAFETY: a pipeline does not need its module once it is made.
        unsafe { raw.destroy_shader_module(module, None) };
        let (pipelines, _) =
            created.map_err(|code| self.device.error("vkCreateComputePipelines", code))?;
        self.pipeline = pipelines[0];
        Ok(())
    }

    /// How many pieces of memory the shader uses.
    #[must_use]
    pub fn binding_count(&self) -> usize {
        self.element_sizes.len()
    }

    /// Bytes that each binding needs at least.
    pub(crate) fn element_sizes(&self) -> &[usize] {
        &self.element_sizes
    }

    pub(crate) fn device(&self) -> &Arc<VideoDevice> {
        &self.device
    }

    pub(crate) fn set_layout(&self) -> vk::DescriptorSetLayout {
        self.set_layout
    }

    pub(crate) fn pipeline_layout(&self) -> vk::PipelineLayout {
        self.pipeline_layout
    }

    pub(crate) fn pipeline(&self) -> vk::Pipeline {
        self.pipeline
    }
}

impl Drop for ComputeShader {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        let raw = self.device.device();
        // SAFETY: submissions hold the shaders they run until the GPU is done
        // with them. Null handles are ignored.
        unsafe {
            raw.destroy_pipeline(self.pipeline, None);
            raw.destroy_pipeline_layout(self.pipeline_layout, None);
            raw.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
