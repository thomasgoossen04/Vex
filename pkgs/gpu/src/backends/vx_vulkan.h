/* vx_vulkan.h: zero-dependency Vulkan 1.3 + Bindless + Hardware Raytracing backend shim.
 *
 * Dynamically loads libvulkan.so.1 / vulkan-1.dll at runtime, and on macOS the Vulkan loader or
 * MoltenVK directly (Homebrew / Vulkan SDK paths are searched; no Vulkan SDK headers required to
 * compile Vex programs). Supports:
 *   - Vulkan 1.3 dynamic rendering (swapchain + offscreen textures + depth)
 *   - Vulkan 1.2 descriptor indexing (global bindless buffers, textures, samplers, TLAS)
 *   - Full raster pipeline state (blending, depth, culling, front-face, topology, wireframe)
 *   - Compute pipelines + pipeline barriers + staging texture upload/readback
 *   - Linux X11 (VK_KHR_xlib_surface), Wayland (VK_KHR_wayland_surface), Windows (VK_KHR_win32_surface), &
 *     macOS (VK_EXT_metal_surface on a CAMetalLayer, via MoltenVK + VK_KHR_portability_*) swapchains
 *   - Hardware raytracing (VK_KHR_acceleration_structure, VK_KHR_ray_query, VK_KHR_ray_tracing_pipeline)
 */
#ifndef VX_VULKAN_H
#define VX_VULKAN_H

#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200809L
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../vx_gpu_registry.h"

#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#else
#include <dlfcn.h>
#endif
#if defined(__APPLE__)
#include "../vx_objc.h"
#endif

/* Minimal Vulkan 1.3 ABI definitions (64-bit dispatchable / non-dispatchable handles) */
typedef uint32_t vx_VkFlags;
typedef uint32_t vx_VkBool32;
typedef uint64_t vx_VkDeviceSize;
typedef uint64_t vx_VkDeviceAddress;
typedef int32_t  vx_VkResult;
typedef void*    vx_VkInstance;
typedef void*    vx_VkPhysicalDevice;
typedef void*    vx_VkDevice;
typedef void*    vx_VkQueue;
typedef void*    vx_VkCommandBuffer;
typedef uint64_t vx_VkBuffer;
typedef uint64_t vx_VkImage;
typedef uint64_t vx_VkImageView;
typedef uint64_t vx_VkSampler;
typedef uint64_t vx_VkDeviceMemory;
typedef uint64_t vx_VkShaderModule;
typedef uint64_t vx_VkPipelineLayout;
typedef uint64_t vx_VkPipeline;
typedef uint64_t vx_VkDescriptorSetLayout;
typedef uint64_t vx_VkDescriptorPool;
typedef uint64_t vx_VkDescriptorSet;
typedef uint64_t vx_VkCommandPool;
typedef uint64_t vx_VkFence;
typedef uint64_t vx_VkSemaphore;
typedef uint64_t vx_VkSurfaceKHR;
typedef uint64_t vx_VkSwapchainKHR;
typedef uint64_t vx_VkAccelerationStructureKHR;
typedef uint64_t vx_VkQueryPool;

#define VX_VK_SUCCESS                     0
#define VX_VK_SUBOPTIMAL_KHR              1000001003
#define VX_VK_ERROR_OUT_OF_DATE_KHR       (-1000001004)
#define VX_VK_MAKE_VERSION(maj, min, pat) (((uint32_t)(maj) << 22) | ((uint32_t)(min) << 12) | (uint32_t)(pat))
#define VX_VK_API_VERSION_1_3             VX_VK_MAKE_VERSION(1, 3, 0)

#define VX_VK_STRUCTURE_TYPE_APP_INFO                     0
#define VX_VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO         1
#define VX_VK_STRUCTURE_TYPE_DEVICE_QUEUE_INFO            2
#define VX_VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO           3
#define VX_VK_STRUCTURE_TYPE_SUBMIT_INFO                  4
#define VX_VK_STRUCTURE_TYPE_MEMORY_ALLOC_INFO            5
#define VX_VK_STRUCTURE_TYPE_FENCE_CREATE_INFO            8
#define VX_VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO        9
#define VX_VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO           12
#define VX_VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO            14
#define VX_VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO       15
#define VX_VK_STRUCTURE_TYPE_SHADER_MODULE_INFO           16
#define VX_VK_STRUCTURE_TYPE_SHADER_STAGE_INFO            18
#define VX_VK_STRUCTURE_TYPE_VERTEX_INPUT_INFO            19
#define VX_VK_STRUCTURE_TYPE_INPUT_ASSEMBLY_INFO          20
#define VX_VK_STRUCTURE_TYPE_VIEWPORT_STATE_INFO          22
#define VX_VK_STRUCTURE_TYPE_RASTER_STATE_INFO            23
#define VX_VK_STRUCTURE_TYPE_MULTISAMPLE_INFO             24
#define VX_VK_STRUCTURE_TYPE_DEPTH_STENCIL_INFO           25
#define VX_VK_STRUCTURE_TYPE_COLOR_BLEND_INFO             26
#define VX_VK_STRUCTURE_TYPE_DYNAMIC_STATE_INFO           27
#define VX_VK_STRUCTURE_TYPE_GRAPHICS_PIPE_INFO           28
#define VX_VK_STRUCTURE_TYPE_COMPUTE_PIPE_INFO            29
#define VX_VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_INFO         30
#define VX_VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO          31
#define VX_VK_STRUCTURE_TYPE_DESC_SET_LAYOUT_INFO         32
#define VX_VK_STRUCTURE_TYPE_DESC_POOL_INFO               33
#define VX_VK_STRUCTURE_TYPE_DESC_SET_ALLOC_INFO          34
#define VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET               35
#define VX_VK_STRUCTURE_TYPE_CMD_POOL_INFO                39
#define VX_VK_STRUCTURE_TYPE_CMD_BUF_ALLOC_INFO           40
#define VX_VK_STRUCTURE_TYPE_CMD_BUF_BEGIN_INFO           42
#define VX_VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO       11
#define VX_VK_STRUCTURE_TYPE_BUFFER_MEM_BARRIER           44
#define VX_VK_STRUCTURE_TYPE_IMAGE_MEM_BARRIER            45
#define VX_VK_STRUCTURE_TYPE_MEMORY_BARRIER               46
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_VK12_FEAT       51
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_VK13_FEAT       53
#define VX_VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO        1000001000
#define VX_VK_STRUCTURE_TYPE_PRESENT_INFO                 1000001001
#define VX_VK_STRUCTURE_TYPE_XLIB_SURFACE_INFO            1000004000
#define VX_VK_STRUCTURE_TYPE_WAYLAND_SURFACE_INFO         1000006000
#define VX_VK_STRUCTURE_TYPE_WIN32_SURFACE_INFO           1000009000
#define VX_VK_STRUCTURE_TYPE_METAL_SURFACE_INFO           1000217000
#define VX_VK_INSTANCE_CREATE_ENUMERATE_PORTABILITY_BIT   0x00000001u
#define VX_VK_STRUCTURE_TYPE_RENDERING_INFO               1000044000
#define VX_VK_STRUCTURE_TYPE_RENDERING_ATTACH_INFO        1000044001
#define VX_VK_STRUCTURE_TYPE_PIPE_RENDERING_INFO          1000044002
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_FEATURES2       1000059000
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_PROPS2          1000059001
#define VX_VK_STRUCTURE_TYPE_DEBUG_UTILS_LABEL            1000128002
#define VX_VK_STRUCTURE_TYPE_MEM_ALLOC_FLAGS_INFO         1000060000
#define VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_GEOM_INFO        1000150000
#define VX_VK_STRUCTURE_TYPE_ACCEL_DEV_ADDR_INFO          1000150002
#define VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_INSTANCES_DATA    1000150004
#define VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_TRIANGLES_DATA    1000150005
#define VX_VK_STRUCTURE_TYPE_ACCEL_GEOM                   1000150006
#define VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET_ACCEL         1000150007
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_ACCEL_FEAT      1000150013
#define VX_VK_STRUCTURE_TYPE_RT_PIPE_CREATE_INFO          1000150015
#define VX_VK_STRUCTURE_TYPE_RT_SHADER_GROUP_INFO         1000150016
#define VX_VK_STRUCTURE_TYPE_ACCEL_CREATE_INFO            1000150017
#define VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_SIZES_INFO       1000150020
#define VX_VK_STRUCTURE_TYPE_DESC_SET_BINDING_FLAGS_INFO  1000161000
#define VX_VK_STRUCTURE_TYPE_BUF_DEV_ADDR_INFO            1000244001
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RT_PIPE_FEAT    1000347000
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RT_PIPE_PROPS   1000347001
#define VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RAY_QUERY_FEAT  1000348013

#define VX_VK_SWAPCHAIN_TEX_BASE           0x7F000000u

#define VX_VK_IMAGE_LAYOUT_UNDEFINED       0u
#define VX_VK_IMAGE_LAYOUT_GENERAL         1u
#define VX_VK_IMAGE_LAYOUT_COLOR_ATTACH    2u
#define VX_VK_IMAGE_LAYOUT_DEPTH_ATTACH    3u
#define VX_VK_IMAGE_LAYOUT_DEPTH_READ_ONLY 4u
#define VX_VK_IMAGE_LAYOUT_SHADER_READ     5u
#define VX_VK_IMAGE_LAYOUT_TRANSFER_SRC    6u
#define VX_VK_IMAGE_LAYOUT_TRANSFER_DST    7u
#define VX_VK_IMAGE_LAYOUT_PRESENT_SRC     1000001002u

#define VX_VK_QUEUE_GRAPHICS_BIT           0x00000001u
#define VX_VK_QUEUE_COMPUTE_BIT            0x00000002u

#define VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL  0x00000001u
#define VX_VK_MEMORY_PROPERTY_HOST_VISIBLE  0x00000002u
#define VX_VK_MEMORY_PROPERTY_HOST_COHERENT 0x00000004u

#define VX_VK_BUFFER_USAGE_TRANSFER_SRC     0x00000001u
#define VX_VK_BUFFER_USAGE_TRANSFER_DST     0x00000002u
#define VX_VK_BUFFER_USAGE_UNIFORM          0x00000010u
#define VX_VK_BUFFER_USAGE_STORAGE          0x00000020u
#define VX_VK_BUFFER_USAGE_INDEX            0x00000040u
#define VX_VK_BUFFER_USAGE_VERTEX           0x00000080u
#define VX_VK_BUFFER_USAGE_INDIRECT         0x00000100u
#define VX_VK_BUFFER_USAGE_SHADER_BINDING_TABLE 0x00000400u
#define VX_VK_BUFFER_USAGE_SHADER_DEV_ADDR  0x00020000u
#define VX_VK_BUFFER_USAGE_ACCEL_BUILD_IN   0x00080000u
#define VX_VK_BUFFER_USAGE_ACCEL_STORAGE    0x00100000u

#define VX_VK_IMAGE_USAGE_TRANSFER_SRC      0x00000001u
#define VX_VK_IMAGE_USAGE_TRANSFER_DST      0x00000002u
#define VX_VK_IMAGE_USAGE_SAMPLED           0x00000004u
#define VX_VK_IMAGE_USAGE_STORAGE           0x00000008u
#define VX_VK_IMAGE_USAGE_COLOR_ATTACH      0x00000010u
#define VX_VK_IMAGE_USAGE_DEPTH_ATTACH      0x00000020u

#define VX_VK_SHADER_STAGE_VERTEX_BIT       0x00000001u
#define VX_VK_SHADER_STAGE_FRAGMENT_BIT     0x00000010u
#define VX_VK_SHADER_STAGE_COMPUTE_BIT      0x00000020u
#define VX_VK_SHADER_STAGE_RAYGEN_BIT       0x00000100u
#define VX_VK_SHADER_STAGE_ANY_HIT_BIT      0x00000200u
#define VX_VK_SHADER_STAGE_CLOSEST_HIT_BIT  0x00000400u
#define VX_VK_SHADER_STAGE_MISS_BIT         0x00000800u
#define VX_VK_SHADER_STAGE_ALL              0x7FFFFFFFu

#define VX_VK_DESCRIPTOR_TYPE_SAMPLER       0u
#define VX_VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE 2u
#define VX_VK_DESCRIPTOR_TYPE_STORAGE_IMAGE 3u
#define VX_VK_DESCRIPTOR_TYPE_STORAGE_BUF   7u
#define VX_VK_DESCRIPTOR_TYPE_ACCEL_STRUCT  1000150000u

#define VX_VK_FORMAT_R8_UNORM               9u
#define VX_VK_FORMAT_R8G8_UNORM             16u
#define VX_VK_FORMAT_R8G8B8A8_UNORM         37u
#define VX_VK_FORMAT_R8G8B8A8_SRGB          43u
#define VX_VK_FORMAT_B8G8R8A8_UNORM         44u
#define VX_VK_FORMAT_B8G8R8A8_SRGB          50u
#define VX_VK_FORMAT_A2B10G10R10_UNORM_PACK32 64u
#define VX_VK_FORMAT_R16_SFLOAT             76u
#define VX_VK_FORMAT_R16G16_SFLOAT          83u
#define VX_VK_FORMAT_R16G16B16A16_SFLOAT    97u
#define VX_VK_FORMAT_R32_UINT               98u
#define VX_VK_FORMAT_R32_SINT               99u
#define VX_VK_FORMAT_R32_SFLOAT             100u
#define VX_VK_FORMAT_R32G32_SFLOAT          103u
#define VX_VK_FORMAT_R32G32B32_SFLOAT       106u
#define VX_VK_FORMAT_R32G32B32A32_SFLOAT    109u
#define VX_VK_FORMAT_D32_SFLOAT             126u
#define VX_VK_FORMAT_D24_UNORM_S8_UINT      129u
#define VX_VK_FORMAT_D16_UNORM              124u
#define VX_VK_FORMAT_D32_SFLOAT_S8_UINT     130u
#define VX_VK_FORMAT_B10G11R11_UFLOAT_PACK32 122u
#define VX_VK_FORMAT_BC1_RGBA_UNORM_BLOCK   133u
#define VX_VK_FORMAT_BC1_RGBA_SRGB_BLOCK    134u
#define VX_VK_FORMAT_BC3_UNORM_BLOCK        137u
#define VX_VK_FORMAT_BC3_SRGB_BLOCK         138u
#define VX_VK_FORMAT_BC4_UNORM_BLOCK        139u
#define VX_VK_FORMAT_BC5_UNORM_BLOCK        141u
#define VX_VK_FORMAT_BC6H_UFLOAT_BLOCK      143u
#define VX_VK_FORMAT_BC7_UNORM_BLOCK        145u
#define VX_VK_FORMAT_BC7_SRGB_BLOCK         146u
#define VX_VK_FORMAT_ASTC_4x4_UNORM_BLOCK   157u
#define VX_VK_FORMAT_ASTC_4x4_SRGB_BLOCK    158u

#define VX_VK_MAX_RES                       512u

/* Core Vulkan structs */
typedef struct vx_VkApplicationInfo {
    uint32_t sType;
    const void* pNext;
    const char* pApplicationName;
    uint32_t applicationVersion;
    const char* pEngineName;
    uint32_t engineVersion;
    uint32_t apiVersion;
} vx_VkApplicationInfo;

typedef struct vx_VkInstanceCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    const vx_VkApplicationInfo* pApplicationInfo;
    uint32_t enabledLayerCount;
    const char* const* ppEnabledLayerNames;
    uint32_t enabledExtensionCount;
    const char* const* ppEnabledExtensionNames;
} vx_VkInstanceCreateInfo;

typedef struct vx_VkPhysicalDeviceLimits {
    uint32_t maxImageDimension1D;
    uint32_t maxImageDimension2D;
    uint32_t maxImageDimension3D;
    uint32_t maxImageDimensionCube;
    uint32_t maxImageArrayLayers;
    uint32_t maxTexelBufferElements;
    uint32_t maxUniformBufferRange;
    uint32_t maxStorageBufferRange;
    uint32_t maxPushConstantsSize;
    uint32_t maxMemoryAllocationCount;
    uint32_t maxSamplerAllocationCount;
    vx_VkDeviceSize bufferImageGranularity;
    vx_VkDeviceSize sparseAddressSpaceSize;
    uint32_t maxBoundDescriptorSets;
    uint32_t maxPerStageDescriptorSamplers;
    uint32_t maxPerStageDescriptorUniformBuffers;
    uint32_t maxPerStageDescriptorStorageBuffers;
    uint32_t maxPerStageDescriptorSampledImages;
    uint32_t maxPerStageDescriptorStorageImages;
    uint32_t maxPerStageDescriptorInputAttachments;
    uint32_t maxPerStageResources;
    uint32_t maxDescriptorSetSamplers;
    uint32_t maxDescriptorSetUniformBuffers;
    uint32_t maxDescriptorSetUniformBuffersDynamic;
    uint32_t maxDescriptorSetStorageBuffers;
    uint32_t maxDescriptorSetStorageBuffersDynamic;
    uint32_t maxDescriptorSetSampledImages;
    uint32_t maxDescriptorSetStorageImages;
    uint32_t maxDescriptorSetInputAttachments;
    uint32_t maxVertexInputAttributes;
    uint32_t maxVertexInputBindings;
    uint32_t maxVertexInputAttributeOffset;
    uint32_t maxVertexInputBindingStride;
    uint32_t maxVertexOutputComponents;
    uint32_t maxTessellationGenerationLevel;
    uint32_t maxTessellationPatchSize;
    uint32_t maxTessellationControlPerVertexInputComponents;
    uint32_t maxTessellationControlPerVertexOutputComponents;
    uint32_t maxTessellationControlPerPatchOutputComponents;
    uint32_t maxTessellationControlTotalOutputComponents;
    uint32_t maxTessellationEvaluationInputComponents;
    uint32_t maxTessellationEvaluationOutputComponents;
    uint32_t maxGeometryShaderInvocations;
    uint32_t maxGeometryInputComponents;
    uint32_t maxGeometryOutputComponents;
    uint32_t maxGeometryOutputVertices;
    uint32_t maxGeometryTotalOutputComponents;
    uint32_t maxFragmentInputComponents;
    uint32_t maxFragmentOutputAttachments;
    uint32_t maxFragmentDualSrcAttachments;
    uint32_t maxFragmentCombinedOutputResources;
    uint32_t maxComputeSharedMemorySize;
    uint32_t maxComputeWorkGroupCount[3];
    uint32_t maxComputeWorkGroupInvocations;
    uint32_t maxComputeWorkGroupSize[3];
    uint32_t subPixelPrecisionBits;
    uint32_t subTexelPrecisionBits;
    uint32_t mipmapPrecisionBits;
    uint32_t maxDrawIndexedIndexValue;
    uint32_t maxDrawIndirectCount;
    float maxSamplerLodBias;
    float maxSamplerAnisotropy;
    uint32_t maxViewports;
    uint32_t maxViewportDimensions[2];
    float viewportBoundsRange[2];
    uint32_t viewportSubPixelBits;
    size_t minMemoryMapAlignment;
    vx_VkDeviceSize minTexelBufferOffsetAlignment;
    vx_VkDeviceSize minUniformBufferOffsetAlignment;
    vx_VkDeviceSize minStorageBufferOffsetAlignment;
    int32_t minTexelOffset;
    uint32_t maxTexelOffset;
    int32_t minTexelGatherOffset;
    uint32_t maxTexelGatherOffset;
    float minInterpolationOffset;
    float maxInterpolationOffset;
    uint32_t subPixelInterpolationOffsetBits;
    uint32_t maxFramebufferWidth;
    uint32_t maxFramebufferHeight;
    uint32_t maxFramebufferLayers;
    vx_VkFlags framebufferColorSampleCounts;
    vx_VkFlags framebufferDepthSampleCounts;
    vx_VkFlags framebufferStencilSampleCounts;
    vx_VkFlags framebufferNoAttachmentsSampleCounts;
    uint32_t maxColorAttachments;
    vx_VkFlags sampledImageColorSampleCounts;
    vx_VkFlags sampledImageIntegerSampleCounts;
    vx_VkFlags sampledImageDepthSampleCounts;
    vx_VkFlags sampledImageStencilSampleCounts;
    vx_VkFlags storageImageSampleCounts;
    uint32_t maxSampleMaskWords;
    vx_VkBool32 timestampComputeAndGraphics;
    float timestampPeriod;
    uint32_t maxClipDistances;
    uint32_t maxCullDistances;
    uint32_t maxCombinedClipAndCullDistances;
    uint32_t discreteQueuePriorities;
    float pointSizeRange[2];
    float lineWidthRange[2];
    float pointSizeGranularity;
    float lineWidthGranularity;
    vx_VkBool32 strictLines;
    vx_VkBool32 standardSampleLocations;
    vx_VkDeviceSize optimalBufferCopyOffsetAlignment;
    vx_VkDeviceSize optimalBufferCopyRowPitchAlignment;
    vx_VkDeviceSize nonCoherentAtomSize;
} vx_VkPhysicalDeviceLimits;

/* VkPhysicalDeviceFeatures: 55 VkBool32 in spec order; indices of the ones Vex enables. */
#define VX_VK_FEAT_COUNT                    55
#define VX_VK_FEAT_IMAGE_CUBE_ARRAY         2
#define VX_VK_FEAT_INDEPENDENT_BLEND        3
#define VX_VK_FEAT_MULTI_DRAW_INDIRECT      9
#define VX_VK_FEAT_DRAW_INDIRECT_FIRST_INST 10
#define VX_VK_FEAT_DEPTH_CLAMP              11
#define VX_VK_FEAT_FILL_MODE_NON_SOLID      13
#define VX_VK_FEAT_SAMPLER_ANISOTROPY       19
#define VX_VK_FEAT_TEX_COMPRESSION_ASTC_LDR 21
#define VX_VK_FEAT_TEX_COMPRESSION_BC       22
#define VX_VK_FEAT_VERTEX_STORES            25
#define VX_VK_FEAT_FRAGMENT_STORES          26
#define VX_VK_FEAT_STORAGE_IMAGE_READ_ANY   31
#define VX_VK_FEAT_STORAGE_IMAGE_WRITE_ANY  32
#define VX_VK_FEAT_SAMPLED_IMAGE_DYN_INDEX  34
#define VX_VK_FEAT_STORAGE_BUFFER_DYN_INDEX 35
#define VX_VK_FEAT_STORAGE_IMAGE_DYN_INDEX  36
#define VX_VK_FEAT_SHADER_INT64             40
typedef struct vx_VkPhysicalDeviceFeatures {
    vx_VkBool32 f[VX_VK_FEAT_COUNT];
} vx_VkPhysicalDeviceFeatures;

typedef struct vx_VkFormatProperties {
    vx_VkFlags linearTilingFeatures;
    vx_VkFlags optimalTilingFeatures;
    vx_VkFlags bufferFeatures;
} vx_VkFormatProperties;

typedef struct vx_VkPhysicalDeviceFeatures2 {
    uint32_t sType;
    void* pNext;
    vx_VkPhysicalDeviceFeatures features;
} vx_VkPhysicalDeviceFeatures2;

typedef struct vx_VkPhysicalDeviceProperties {
    uint32_t apiVersion;
    uint32_t driverVersion;
    uint32_t vendorID;
    uint32_t deviceID;
    uint32_t deviceType;
    char deviceName[256];
    uint8_t pipelineCacheUUID[16];
    vx_VkPhysicalDeviceLimits limits;
    uint32_t sparse_pad[16];
} vx_VkPhysicalDeviceProperties;

typedef struct vx_VkPhysicalDeviceProperties2 {
    uint32_t sType;
    void* pNext;
    vx_VkPhysicalDeviceProperties properties;
} vx_VkPhysicalDeviceProperties2;

typedef struct vx_VkPhysicalDeviceRayTracingPipelinePropertiesKHR {
    uint32_t sType;
    void* pNext;
    uint32_t shaderGroupHandleSize;
    uint32_t maxRayRecursionDepth;
    uint32_t maxShaderGroupStride;
    uint32_t shaderGroupBaseAlignment;
    uint32_t shaderGroupHandleCaptureReplaySize;
    uint32_t maxRayDispatchInvocationCount;
    uint32_t shaderGroupHandleAlignment;
    uint32_t maxRayHitAttributeSize;
} vx_VkPhysicalDeviceRayTracingPipelinePropertiesKHR;

typedef struct vx_VkExtensionProperties {
    char extensionName[256];
    uint32_t specVersion;
} vx_VkExtensionProperties;

typedef struct vx_VkQueueFamilyProperties {
    vx_VkFlags queueFlags;
    uint32_t queueCount;
    uint32_t timestampValidBits;
    uint32_t minImageTransferGranularity[3];
} vx_VkQueueFamilyProperties;

typedef struct vx_VkDeviceQueueCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t queueFamilyIndex;
    uint32_t queueCount;
    const float* pQueuePriorities;
} vx_VkDeviceQueueCreateInfo;

typedef struct vx_VkPhysicalDeviceVulkan12Features {
    uint32_t sType;
    void* pNext;
    vx_VkBool32 samplerMirrorClampToEdge;
    vx_VkBool32 drawIndirectCount;
    vx_VkBool32 storageBuffer8BitAccess;
    vx_VkBool32 uniformAndStorageBuffer8BitAccess;
    vx_VkBool32 storagePushConstant8;
    vx_VkBool32 shaderBufferInt64Atomics;
    vx_VkBool32 shaderSharedInt64Atomics;
    vx_VkBool32 shaderFloat16;
    vx_VkBool32 shaderInt8;
    vx_VkBool32 descriptorIndexing;
    vx_VkBool32 shaderInputAttachmentArrayDynamicIndexing;
    vx_VkBool32 shaderUniformTexelBufferArrayDynamicIndexing;
    vx_VkBool32 shaderStorageTexelBufferArrayDynamicIndexing;
    vx_VkBool32 shaderUniformBufferArrayNonUniformIndexing;
    vx_VkBool32 shaderSampledImageArrayNonUniformIndexing;
    vx_VkBool32 shaderStorageBufferArrayNonUniformIndexing;
    vx_VkBool32 shaderStorageImageArrayNonUniformIndexing;
    vx_VkBool32 shaderInputAttachmentArrayNonUniformIndexing;
    vx_VkBool32 shaderUniformTexelBufferArrayNonUniformIndexing;
    vx_VkBool32 shaderStorageTexelBufferArrayNonUniformIndexing;
    vx_VkBool32 descriptorBindingUniformBufferUpdateAfterBind;
    vx_VkBool32 descriptorBindingSampledImageUpdateAfterBind;
    vx_VkBool32 descriptorBindingStorageImageUpdateAfterBind;
    vx_VkBool32 descriptorBindingStorageBufferUpdateAfterBind;
    vx_VkBool32 descriptorBindingUniformTexelBufferUpdateAfterBind;
    vx_VkBool32 descriptorBindingStorageTexelBufferUpdateAfterBind;
    vx_VkBool32 descriptorBindingUpdateUnusedWhilePending;
    vx_VkBool32 descriptorBindingPartiallyBound;
    vx_VkBool32 descriptorBindingVariableDescriptorCount;
    vx_VkBool32 runtimeDescriptorArray;
    vx_VkBool32 samplerFilterMinmax;
    vx_VkBool32 scalarBlockLayout;
    vx_VkBool32 imagelessFramebuffer;
    vx_VkBool32 uniformBufferStandardLayout;
    vx_VkBool32 shaderSubgroupExtendedTypes;
    vx_VkBool32 separateDepthStencilLayouts;
    vx_VkBool32 hostQueryReset;
    vx_VkBool32 timelineSemaphore;
    vx_VkBool32 bufferDeviceAddress;
    vx_VkBool32 bufferDeviceAddressCaptureReplay;
    vx_VkBool32 bufferDeviceAddressMultiDevice;
    vx_VkBool32 vulkanMemoryModel;
    vx_VkBool32 vulkanMemoryModelDeviceScope;
    vx_VkBool32 vulkanMemoryModelAvailabilityVisibilityChains;
    vx_VkBool32 shaderOutputViewportIndex;
    vx_VkBool32 shaderOutputLayer;
    vx_VkBool32 subgroupBroadcastDynamicId;
} vx_VkPhysicalDeviceVulkan12Features;

typedef struct vx_VkPhysicalDeviceVulkan13Features {
    uint32_t sType;
    void* pNext;
    vx_VkBool32 robustImageAccess;
    vx_VkBool32 inlineUniformBlock;
    vx_VkBool32 descriptorBindingInlineUniformBlockUpdateAfterBind;
    vx_VkBool32 pipelineCreationCacheControl;
    vx_VkBool32 privateData;
    vx_VkBool32 shaderDemoteToHelperInvocation;
    vx_VkBool32 shaderTerminateInvocation;
    vx_VkBool32 subgroupSizeControl;
    vx_VkBool32 computeFullSubgroups;
    vx_VkBool32 synchronization2;
    vx_VkBool32 textureCompressionASTC_HDR;
    vx_VkBool32 shaderZeroInitializeWorkgroupMemory;
    vx_VkBool32 dynamicRendering;
    vx_VkBool32 shaderIntegerDotProduct;
    vx_VkBool32 maintenance4;
} vx_VkPhysicalDeviceVulkan13Features;

typedef struct vx_VkPhysicalDeviceAccelerationStructureFeaturesKHR {
    uint32_t sType;
    void* pNext;
    vx_VkBool32 accelerationStructure;
    vx_VkBool32 accelerationStructureCaptureReplay;
    vx_VkBool32 accelerationStructureIndirectBuild;
    vx_VkBool32 accelerationStructureHostCommands;
    vx_VkBool32 descriptorBindingAccelerationStructureUpdateAfterBind;
} vx_VkPhysicalDeviceAccelerationStructureFeaturesKHR;

typedef struct vx_VkPhysicalDeviceRayQueryFeaturesKHR {
    uint32_t sType;
    void* pNext;
    vx_VkBool32 rayQuery;
} vx_VkPhysicalDeviceRayQueryFeaturesKHR;

typedef struct vx_VkPhysicalDeviceRayTracingPipelineFeaturesKHR {
    uint32_t sType;
    void* pNext;
    vx_VkBool32 rayTracingPipeline;
    vx_VkBool32 rayTracingPipelineShaderGroupHandleCaptureReplay;
    vx_VkBool32 rayTracingPipelineShaderGroupHandleCaptureReplayMixed;
    vx_VkBool32 rayTracingPipelineTraceRaysIndirect;
    vx_VkBool32 rayTraversalPrimitiveCulling;
} vx_VkPhysicalDeviceRayTracingPipelineFeaturesKHR;

typedef struct vx_VkDeviceCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t queueCreateInfoCount;
    const vx_VkDeviceQueueCreateInfo* pQueueCreateInfos;
    uint32_t enabledLayerCount;
    const char* const* ppEnabledLayerNames;
    uint32_t enabledExtensionCount;
    const char* const* ppEnabledExtensionNames;
    const void* pEnabledFeatures;
} vx_VkDeviceCreateInfo;

typedef struct vx_VkMemoryType {
    vx_VkFlags propertyFlags;
    uint32_t heapIndex;
} vx_VkMemoryType;

typedef struct vx_VkMemoryHeap {
    vx_VkDeviceSize size;
    vx_VkFlags flags;
} vx_VkMemoryHeap;

typedef struct vx_VkPhysicalDeviceMemoryProperties {
    uint32_t memoryTypeCount;
    vx_VkMemoryType memoryTypes[32];
    uint32_t memoryHeapCount;
    vx_VkMemoryHeap memoryHeaps[16];
} vx_VkPhysicalDeviceMemoryProperties;

typedef struct vx_VkMemoryRequirements {
    vx_VkDeviceSize size;
    vx_VkDeviceSize alignment;
    uint32_t memoryTypeBits;
} vx_VkMemoryRequirements;

typedef struct vx_VkMemoryAllocateFlagsInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t deviceMask;
} vx_VkMemoryAllocateFlagsInfo;

typedef struct vx_VkMemoryAllocateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkDeviceSize allocationSize;
    uint32_t memoryTypeIndex;
} vx_VkMemoryAllocateInfo;

typedef struct vx_VkBufferCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkDeviceSize size;
    vx_VkFlags usage;
    uint32_t sharingMode;
    uint32_t queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
} vx_VkBufferCreateInfo;

typedef struct vx_VkBufferDeviceAddressInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkBuffer buffer;
} vx_VkBufferDeviceAddressInfo;

typedef struct vx_VkBufferCopy {
    vx_VkDeviceSize srcOffset;
    vx_VkDeviceSize dstOffset;
    vx_VkDeviceSize size;
} vx_VkBufferCopy;

typedef struct vx_VkExtent2D { uint32_t width, height; } vx_VkExtent2D;
typedef struct vx_VkOffset2D { int32_t x, y; } vx_VkOffset2D;
typedef struct vx_VkRect2D { vx_VkOffset2D offset; vx_VkExtent2D extent; } vx_VkRect2D;
typedef struct vx_VkExtent3D { uint32_t width, height, depth; } vx_VkExtent3D;
typedef struct vx_VkOffset3D { int32_t x, y, z; } vx_VkOffset3D;
typedef struct vx_VkViewport { float x, y, width, height, minDepth, maxDepth; } vx_VkViewport;

typedef struct vx_VkImageCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t imageType;
    uint32_t format;
    vx_VkExtent3D extent;
    uint32_t mipLevels;
    uint32_t arrayLayers;
    uint32_t samples;
    uint32_t tiling;
    vx_VkFlags usage;
    uint32_t sharingMode;
    uint32_t queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    uint32_t initialLayout;
} vx_VkImageCreateInfo;

typedef struct vx_VkImageSubresourceLayers {
    vx_VkFlags aspectMask;
    uint32_t mipLevel;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} vx_VkImageSubresourceLayers;

typedef struct vx_VkBufferImageCopy {
    vx_VkDeviceSize bufferOffset;
    uint32_t bufferRowLength;
    uint32_t bufferImageHeight;
    vx_VkImageSubresourceLayers imageSubresource;
    vx_VkOffset3D imageOffset;
    vx_VkExtent3D imageExtent;
} vx_VkBufferImageCopy;

typedef struct vx_VkImageSubresourceRange {
    vx_VkFlags aspectMask;
    uint32_t baseMipLevel;
    uint32_t levelCount;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} vx_VkImageSubresourceRange;

typedef struct vx_VkComponentMapping { uint32_t r, g, b, a; } vx_VkComponentMapping;

typedef struct vx_VkImageViewCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkImage image;
    uint32_t viewType;
    uint32_t format;
    vx_VkComponentMapping components;
    vx_VkImageSubresourceRange subresourceRange;
} vx_VkImageViewCreateInfo;

typedef struct vx_VkImageMemoryBarrier {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags srcAccessMask;
    vx_VkFlags dstAccessMask;
    uint32_t oldLayout;
    uint32_t newLayout;
    uint32_t srcQueueFamilyIndex;
    uint32_t dstQueueFamilyIndex;
    vx_VkImage image;
    vx_VkImageSubresourceRange subresourceRange;
} vx_VkImageMemoryBarrier;

typedef struct vx_VkMemoryBarrier {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags srcAccessMask;
    vx_VkFlags dstAccessMask;
} vx_VkMemoryBarrier;

typedef struct vx_VkBufferMemoryBarrier {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags srcAccessMask;
    vx_VkFlags dstAccessMask;
    uint32_t srcQueueFamilyIndex;
    uint32_t dstQueueFamilyIndex;
    vx_VkBuffer buffer;
    vx_VkDeviceSize offset;
    vx_VkDeviceSize size;
} vx_VkBufferMemoryBarrier;

typedef struct vx_VkImageCopy {
    vx_VkImageSubresourceLayers srcSubresource;
    vx_VkOffset3D srcOffset;
    vx_VkImageSubresourceLayers dstSubresource;
    vx_VkOffset3D dstOffset;
    vx_VkExtent3D extent;
} vx_VkImageCopy;

typedef struct vx_VkImageBlit {
    vx_VkImageSubresourceLayers srcSubresource;
    vx_VkOffset3D srcOffsets[2];
    vx_VkImageSubresourceLayers dstSubresource;
    vx_VkOffset3D dstOffsets[2];
} vx_VkImageBlit;

typedef struct vx_VkFenceCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
} vx_VkFenceCreateInfo;

typedef struct vx_VkQueryPoolCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t queryType;
    uint32_t queryCount;
    vx_VkFlags pipelineStatistics;
} vx_VkQueryPoolCreateInfo;

typedef struct vx_VkDebugUtilsLabelEXT {
    uint32_t sType;
    const void* pNext;
    const char* pLabelName;
    float color[4];
} vx_VkDebugUtilsLabelEXT;

typedef struct vx_VkLayerProperties {
    char layerName[256];
    uint32_t specVersion;
    uint32_t implementationVersion;
    char description[256];
} vx_VkLayerProperties;

typedef struct vx_VkDescriptorSetLayoutBinding {
    uint32_t binding;
    uint32_t descriptorType;
    uint32_t descriptorCount;
    vx_VkFlags stageFlags;
    const vx_VkSampler* pImmutableSamplers;
} vx_VkDescriptorSetLayoutBinding;

typedef struct vx_VkDescriptorSetLayoutBindingFlagsCreateInfo {
    uint32_t sType;
    const void* pNext;
    uint32_t bindingCount;
    const vx_VkFlags* pBindingFlags;
} vx_VkDescriptorSetLayoutBindingFlagsCreateInfo;

typedef struct vx_VkDescriptorSetLayoutCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t bindingCount;
    const vx_VkDescriptorSetLayoutBinding* pBindings;
} vx_VkDescriptorSetLayoutCreateInfo;

typedef struct vx_VkDescriptorPoolSize {
    uint32_t type;
    uint32_t descriptorCount;
} vx_VkDescriptorPoolSize;

typedef struct vx_VkDescriptorPoolCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t maxSets;
    uint32_t poolSizeCount;
    const vx_VkDescriptorPoolSize* pPoolSizes;
} vx_VkDescriptorPoolCreateInfo;

typedef struct vx_VkDescriptorSetAllocateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkDescriptorPool descriptorPool;
    uint32_t descriptorSetCount;
    const vx_VkDescriptorSetLayout* pSetLayouts;
} vx_VkDescriptorSetAllocateInfo;

typedef struct vx_VkDescriptorBufferInfo {
    vx_VkBuffer buffer;
    vx_VkDeviceSize offset;
    vx_VkDeviceSize range;
} vx_VkDescriptorBufferInfo;

typedef struct vx_VkDescriptorImageInfo {
    vx_VkSampler sampler;
    vx_VkImageView imageView;
    uint32_t imageLayout;
} vx_VkDescriptorImageInfo;

typedef struct vx_VkWriteDescriptorSetAccelerationStructureKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t accelerationStructureCount;
    const vx_VkAccelerationStructureKHR* pAccelerationStructures;
} vx_VkWriteDescriptorSetAccelerationStructureKHR;

typedef struct vx_VkWriteDescriptorSet {
    uint32_t sType;
    const void* pNext;
    vx_VkDescriptorSet dstSet;
    uint32_t dstBinding;
    uint32_t dstArrayElement;
    uint32_t descriptorCount;
    uint32_t descriptorType;
    const vx_VkDescriptorImageInfo* pImageInfo;
    const vx_VkDescriptorBufferInfo* pBufferInfo;
    const uint64_t* pTexelBufferView;
} vx_VkWriteDescriptorSet;

typedef struct vx_VkShaderModuleCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    size_t codeSize;
    const uint32_t* pCode;
} vx_VkShaderModuleCreateInfo;

typedef struct vx_VkPushConstantRange {
    vx_VkFlags stageFlags;
    uint32_t offset;
    uint32_t size;
} vx_VkPushConstantRange;

typedef struct vx_VkPipelineLayoutCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t setLayoutCount;
    const vx_VkDescriptorSetLayout* pSetLayouts;
    uint32_t pushConstantRangeCount;
    const vx_VkPushConstantRange* pPushConstantRanges;
} vx_VkPipelineLayoutCreateInfo;

typedef struct vx_VkPipelineShaderStageCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkFlags stage;
    vx_VkShaderModule module;
    const char* pName;
    const void* pSpecializationInfo;
} vx_VkPipelineShaderStageCreateInfo;

typedef struct vx_VkComputePipelineCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkPipelineShaderStageCreateInfo stage;
    vx_VkPipelineLayout layout;
    vx_VkPipeline basePipelineHandle;
    int32_t basePipelineIndex;
} vx_VkComputePipelineCreateInfo;

typedef struct vx_VkCommandPoolCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t queueFamilyIndex;
} vx_VkCommandPoolCreateInfo;

typedef struct vx_VkCommandBufferAllocateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkCommandPool commandPool;
    uint32_t level;
    uint32_t commandBufferCount;
} vx_VkCommandBufferAllocateInfo;

typedef struct vx_VkCommandBufferBeginInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    const void* pInheritanceInfo;
} vx_VkCommandBufferBeginInfo;

typedef struct vx_VkSubmitInfo {
    uint32_t sType;
    const void* pNext;
    uint32_t waitSemaphoreCount;
    const void* pWaitSemaphores;
    const void* pWaitDstStageMask;
    uint32_t commandBufferCount;
    const vx_VkCommandBuffer* pCommandBuffers;
    uint32_t signalSemaphoreCount;
    const void* pSignalSemaphores;
} vx_VkSubmitInfo;

typedef struct vx_VkSamplerCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t magFilter;
    uint32_t minFilter;
    uint32_t mipmapMode;
    uint32_t addressModeU;
    uint32_t addressModeV;
    uint32_t addressModeW;
    float mipLodBias;
    vx_VkBool32 anisotropyEnable;
    float maxAnisotropy;
    vx_VkBool32 compareEnable;
    uint32_t compareOp;
    float minLod;
    float maxLod;
    uint32_t borderColor;
    vx_VkBool32 unnormalizedCoordinates;
} vx_VkSamplerCreateInfo;

typedef struct vx_VkXlibSurfaceCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    void* dpy;
    unsigned long window;
} vx_VkXlibSurfaceCreateInfoKHR;

typedef struct vx_VkWaylandSurfaceCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    void* display;
    void* surface;
} vx_VkWaylandSurfaceCreateInfoKHR;

typedef struct vx_VkWin32SurfaceCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    void* hinstance;
    void* hwnd;
} vx_VkWin32SurfaceCreateInfoKHR;

typedef struct vx_VkMetalSurfaceCreateInfoEXT {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    const void* pLayer; /* CAMetalLayer* */
} vx_VkMetalSurfaceCreateInfoEXT;

typedef struct vx_VkSurfaceFormatKHR {
    uint32_t format;
    uint32_t colorSpace;
} vx_VkSurfaceFormatKHR;

typedef struct vx_VkSurfaceCapabilitiesKHR {
    uint32_t minImageCount;
    uint32_t maxImageCount;
    vx_VkExtent2D currentExtent;
    vx_VkExtent2D minImageExtent;
    vx_VkExtent2D maxImageExtent;
    uint32_t maxImageArrayLayers;
    vx_VkFlags supportedTransforms;
    uint32_t currentTransform;
    vx_VkFlags supportedCompositeAlpha;
    vx_VkFlags supportedUsageFlags;
} vx_VkSurfaceCapabilitiesKHR;

typedef struct vx_VkSwapchainCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkSurfaceKHR surface;
    uint32_t minImageCount;
    uint32_t imageFormat;
    uint32_t imageColorSpace;
    vx_VkExtent2D imageExtent;
    uint32_t imageArrayLayers;
    vx_VkFlags imageUsage;
    uint32_t imageSharingMode;
    uint32_t queueFamilyIndexCount;
    const uint32_t* pQueueFamilyIndices;
    uint32_t preTransform;
    uint32_t compositeAlpha;
    uint32_t presentMode;
    vx_VkBool32 clipped;
    vx_VkSwapchainKHR oldSwapchain;
} vx_VkSwapchainCreateInfoKHR;

typedef struct vx_VkSemaphoreCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
} vx_VkSemaphoreCreateInfo;

typedef struct vx_VkPresentInfoKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t waitSemaphoreCount;
    const vx_VkSemaphore* pWaitSemaphores;
    uint32_t swapchainCount;
    const vx_VkSwapchainKHR* pSwapchains;
    const uint32_t* pImageIndices;
    vx_VkResult* pResults;
} vx_VkPresentInfoKHR;

typedef union vx_VkClearValue {
    float float32[4];
    struct { float depth; uint32_t stencil; } depthStencil;
} vx_VkClearValue;

typedef struct vx_VkRenderingAttachmentInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkImageView imageView;
    uint32_t imageLayout;
    uint32_t resolveMode;
    vx_VkImageView resolveImageView;
    uint32_t resolveImageLayout;
    uint32_t loadOp;
    uint32_t storeOp;
    vx_VkClearValue clearValue;
} vx_VkRenderingAttachmentInfo;

typedef struct vx_VkRenderingInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkRect2D renderArea;
    uint32_t layerCount;
    uint32_t viewMask;
    uint32_t colorAttachmentCount;
    const vx_VkRenderingAttachmentInfo* pColorAttachments;
    const vx_VkRenderingAttachmentInfo* pDepthAttachment;
    const vx_VkRenderingAttachmentInfo* pStencilAttachment;
} vx_VkRenderingInfo;

typedef struct vx_VkVertexInputBindingDescription {
    uint32_t binding, stride, inputRate;
} vx_VkVertexInputBindingDescription;

typedef struct vx_VkVertexInputAttributeDescription {
    uint32_t location, binding, format, offset;
} vx_VkVertexInputAttributeDescription;

typedef struct vx_VkPipelineVertexInputStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t vertexBindingDescriptionCount;
    const vx_VkVertexInputBindingDescription* pVertexBindingDescriptions;
    uint32_t vertexAttributeDescriptionCount;
    const vx_VkVertexInputAttributeDescription* pVertexAttributeDescriptions;
} vx_VkPipelineVertexInputStateCreateInfo;

typedef struct vx_VkPipelineInputAssemblyStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t topology;
    vx_VkBool32 primitiveRestartEnable;
} vx_VkPipelineInputAssemblyStateCreateInfo;

typedef struct vx_VkPipelineViewportStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t viewportCount;
    const vx_VkViewport* pViewports;
    uint32_t scissorCount;
    const vx_VkRect2D* pScissors;
} vx_VkPipelineViewportStateCreateInfo;

typedef struct vx_VkPipelineRasterizationStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkBool32 depthClampEnable;
    vx_VkBool32 rasterizerDiscardEnable;
    uint32_t polygonMode;
    vx_VkFlags cullMode;
    uint32_t frontFace;
    vx_VkBool32 depthBiasEnable;
    float depthBiasConstantFactor;
    float depthBiasClamp;
    float depthBiasSlopeFactor;
    float lineWidth;
} vx_VkPipelineRasterizationStateCreateInfo;

typedef struct vx_VkPipelineMultisampleStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t rasterizationSamples;
    vx_VkBool32 sampleShadingEnable;
    float minSampleShading;
    const uint32_t* pSampleMask;
    vx_VkBool32 alphaToCoverageEnable;
    vx_VkBool32 alphaToOneEnable;
} vx_VkPipelineMultisampleStateCreateInfo;

typedef struct vx_VkStencilOpState {
    uint32_t failOp, passOp, depthFailOp, compareOp, compareMask, writeMask, reference;
} vx_VkStencilOpState;

typedef struct vx_VkPipelineDepthStencilStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkBool32 depthTestEnable;
    vx_VkBool32 depthWriteEnable;
    uint32_t depthCompareOp;
    vx_VkBool32 depthBoundsTestEnable;
    vx_VkBool32 stencilTestEnable;
    vx_VkStencilOpState front;
    vx_VkStencilOpState back;
    float minDepthBounds;
    float maxDepthBounds;
} vx_VkPipelineDepthStencilStateCreateInfo;

typedef struct vx_VkPipelineColorBlendAttachmentState {
    vx_VkBool32 blendEnable;
    uint32_t srcColorBlendFactor, dstColorBlendFactor, colorBlendOp;
    uint32_t srcAlphaBlendFactor, dstAlphaBlendFactor, alphaBlendOp;
    vx_VkFlags colorWriteMask;
} vx_VkPipelineColorBlendAttachmentState;

typedef struct vx_VkPipelineColorBlendStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    vx_VkBool32 logicOpEnable;
    uint32_t logicOp;
    uint32_t attachmentCount;
    const vx_VkPipelineColorBlendAttachmentState* pAttachments;
    float blendConstants[4];
} vx_VkPipelineColorBlendStateCreateInfo;

typedef struct vx_VkPipelineDynamicStateCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t dynamicStateCount;
    const uint32_t* pDynamicStates;
} vx_VkPipelineDynamicStateCreateInfo;

typedef struct vx_VkPipelineRenderingCreateInfo {
    uint32_t sType;
    const void* pNext;
    uint32_t viewMask;
    uint32_t colorAttachmentCount;
    const uint32_t* pColorAttachmentFormats;
    uint32_t depthAttachmentFormat;
    uint32_t stencilAttachmentFormat;
} vx_VkPipelineRenderingCreateInfo;

typedef struct vx_VkGraphicsPipelineCreateInfo {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t stageCount;
    const vx_VkPipelineShaderStageCreateInfo* pStages;
    const vx_VkPipelineVertexInputStateCreateInfo* pVertexInputState;
    const vx_VkPipelineInputAssemblyStateCreateInfo* pInputAssemblyState;
    const void* pTessellationState;
    const vx_VkPipelineViewportStateCreateInfo* pViewportState;
    const vx_VkPipelineRasterizationStateCreateInfo* pRasterizationState;
    const vx_VkPipelineMultisampleStateCreateInfo* pMultisampleState;
    const vx_VkPipelineDepthStencilStateCreateInfo* pDepthStencilState;
    const vx_VkPipelineColorBlendStateCreateInfo* pColorBlendState;
    const vx_VkPipelineDynamicStateCreateInfo* pDynamicState;
    vx_VkPipelineLayout layout;
    uint64_t renderPass;
    uint32_t subpass;
    vx_VkPipeline basePipelineHandle;
    int32_t basePipelineIndex;
} vx_VkGraphicsPipelineCreateInfo;

/* Hardware Raytracing structs */
typedef union vx_VkDeviceOrHostAddress {
    vx_VkDeviceAddress deviceAddress;
    const void* hostAddress;
} vx_VkDeviceOrHostAddress;

typedef struct vx_VkAccelerationStructureGeometryTrianglesDataKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t vertexFormat;
    vx_VkDeviceOrHostAddress vertexData;
    vx_VkDeviceSize vertexStride;
    uint32_t maxVertex;
    uint32_t indexType;
    vx_VkDeviceOrHostAddress indexData;
    vx_VkDeviceOrHostAddress transformData;
} vx_VkAccelerationStructureGeometryTrianglesDataKHR;

typedef struct vx_VkAccelerationStructureGeometryInstancesDataKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkBool32 arrayOfPointers;
    vx_VkDeviceOrHostAddress data;
} vx_VkAccelerationStructureGeometryInstancesDataKHR;

typedef union vx_VkAccelerationStructureGeometryDataKHR {
    vx_VkAccelerationStructureGeometryTrianglesDataKHR triangles;
    vx_VkAccelerationStructureGeometryInstancesDataKHR instances;
    uint64_t pad[10];
} vx_VkAccelerationStructureGeometryDataKHR;

typedef struct vx_VkAccelerationStructureGeometryKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t geometryType;
    vx_VkAccelerationStructureGeometryDataKHR geometry;
    vx_VkFlags flags;
} vx_VkAccelerationStructureGeometryKHR;

typedef struct vx_VkAccelerationStructureBuildGeometryInfoKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t type;
    vx_VkFlags flags;
    uint32_t mode;
    vx_VkAccelerationStructureKHR srcAccelerationStructure;
    vx_VkAccelerationStructureKHR dstAccelerationStructure;
    uint32_t geometryCount;
    const vx_VkAccelerationStructureGeometryKHR* pGeometries;
    const vx_VkAccelerationStructureGeometryKHR* const* ppGeometries;
    vx_VkDeviceOrHostAddress scratchData;
} vx_VkAccelerationStructureBuildGeometryInfoKHR;

typedef struct vx_VkAccelerationStructureBuildRangeInfoKHR {
    uint32_t primitiveCount;
    uint32_t primitiveOffset;
    uint32_t firstVertex;
    uint32_t transformOffset;
} vx_VkAccelerationStructureBuildRangeInfoKHR;

typedef struct vx_VkAccelerationStructureBuildSizesInfoKHR {
    uint32_t sType;
    void* pNext;
    vx_VkDeviceSize accelerationStructureSize;
    vx_VkDeviceSize updateScratchSize;
    vx_VkDeviceSize buildScratchSize;
} vx_VkAccelerationStructureBuildSizesInfoKHR;

typedef struct vx_VkAccelerationStructureCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags createFlags;
    vx_VkBuffer buffer;
    vx_VkDeviceSize offset;
    vx_VkDeviceSize size;
    uint32_t type;
    vx_VkDeviceAddress deviceAddress;
} vx_VkAccelerationStructureCreateInfoKHR;

typedef struct vx_VkAccelerationStructureDeviceAddressInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkAccelerationStructureKHR accelerationStructure;
} vx_VkAccelerationStructureDeviceAddressInfoKHR;

typedef struct vx_VkAccelerationStructureInstanceKHR {
    float transform[12];
    uint32_t custom_and_mask;
    uint32_t sbt_and_flags;
    uint64_t accelerationStructureReference;
} vx_VkAccelerationStructureInstanceKHR;

typedef struct vx_VkStridedDeviceAddressRegionKHR {
    vx_VkDeviceAddress deviceAddress;
    vx_VkDeviceSize stride;
    vx_VkDeviceSize size;
} vx_VkStridedDeviceAddressRegionKHR;

typedef struct vx_VkRayTracingShaderGroupCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    uint32_t type;
    uint32_t generalShader;
    uint32_t closestHitShader;
    uint32_t anyHitShader;
    uint32_t intersectionShader;
    const void* pShaderGroupCaptureReplayHandle;
} vx_VkRayTracingShaderGroupCreateInfoKHR;

typedef struct vx_VkRayTracingPipelineCreateInfoKHR {
    uint32_t sType;
    const void* pNext;
    vx_VkFlags flags;
    uint32_t stageCount;
    const vx_VkPipelineShaderStageCreateInfo* pStages;
    uint32_t groupCount;
    const vx_VkRayTracingShaderGroupCreateInfoKHR* pGroups;
    uint32_t maxPipelineRayRecursionDepth;
    const void* pLibraryInfo;
    const void* pLibraryInterface;
    const void* pDynamicState;
    vx_VkPipelineLayout layout;
    vx_VkPipeline basePipelineHandle;
    int32_t basePipelineIndex;
} vx_VkRayTracingPipelineCreateInfoKHR;

/* Resource slot structs */
typedef struct vx_vk_buf_slot {
    bool alive;
    vx_VkBuffer buf;
    vx_VkDeviceMemory mem;
    size_t size;
    vx_VkDeviceAddress dev_addr;
} vx_vk_buf_slot;

typedef struct vx_vk_tex_slot {
    bool alive;
    vx_VkImage img;
    vx_VkDeviceMemory mem;
    vx_VkImageView view;     /* all mips/layers (sampling) */
    vx_VkImageView rt_view;  /* mip 0, layer 0 (render-pass attachment) */
    uint32_t width;
    uint32_t height;
    uint32_t depth;          /* 3D depth (1 otherwise) */
    uint32_t layers;         /* array layers (6 per cube) */
    uint32_t mips;
    uint32_t samples;
    uint32_t fmt_enum;
    uint32_t vk_format;
    uint32_t bpp;            /* bytes per texel block */
    uint32_t block;          /* block width/height: 1, or 4 for compressed formats */
    uint32_t aspect;         /* full aspect mask (depth | stencil for combined formats) */
    uint32_t layout;         /* layout of every subresource, tracked in recording order */
    uint32_t rest;           /* layout between commands: SHADER_READ, or GENERAL for storage textures */
} vx_vk_tex_slot;

/* One command list: its own pool (so lists can be recorded on different threads), buffer and
 * the per-list recording state. */
#define VX_VK_MAX_LISTS 64
typedef struct vx_vk_cmdlist {
    vx_VkCommandPool pool;
    vx_VkCommandBuffer cb;
    uint32_t state;          /* 0 free, 1 recording, 2 in flight */
    uint32_t gen;
    uint64_t value;          /* submission value while in flight */
    uint32_t active_color_tex;
    uint32_t active_resolve_tex;
    uint32_t bound_rt_pipe;
    bool uses_swap;          /* rendered to the acquired swapchain image */
} vx_vk_cmdlist;

#define VX_VK_MAX_BATCHES 64
typedef struct vx_vk_batch {
    vx_VkFence fence;
    uint64_t value;          /* 0 = slot unused */
} vx_vk_batch;

typedef struct vx_vk_query_slot {
    bool alive;
    vx_VkQueryPool pool;
    uint32_t count;
} vx_vk_query_slot;
#define VX_VK_MAX_QUERY_SETS 64

typedef struct vx_vk_smp_slot {
    bool alive;
    vx_VkSampler smp;
} vx_vk_smp_slot;

typedef struct vx_vk_pipe_slot {
    bool alive;
    vx_VkPipeline pipe;
    uint32_t kind; /* 0 = raster, 1 = compute, 2 = raytracing */
    vx_VkBuffer sbt_buf;
    vx_VkDeviceMemory sbt_mem;
    vx_VkStridedDeviceAddressRegionKHR rgen_region;
    vx_VkStridedDeviceAddressRegionKHR miss_region;
    vx_VkStridedDeviceAddressRegionKHR hit_region;
    vx_VkStridedDeviceAddressRegionKHR call_region;
} vx_vk_pipe_slot;

typedef struct vx_vk_blas_slot {
    bool alive;
    vx_VkAccelerationStructureKHR accel;
    vx_VkBuffer storage_buf;
    vx_VkDeviceMemory storage_mem;
    vx_VkBuffer scratch_buf;
    vx_VkDeviceMemory scratch_mem;
    vx_VkDeviceAddress dev_addr;
    uint32_t vert_buf_handle;
    uint32_t vert_stride;
    uint32_t vert_count;
    uint32_t idx_buf_handle;
    uint32_t idx_count;
    bool opaque;
} vx_vk_blas_slot;

typedef struct vx_vk_tlas_slot {
    bool alive;
    vx_VkAccelerationStructureKHR accel;
    vx_VkBuffer storage_buf;
    vx_VkDeviceMemory storage_mem;
    vx_VkBuffer scratch_buf;
    vx_VkDeviceMemory scratch_mem;
    vx_VkBuffer inst_buf;
    vx_VkDeviceMemory inst_mem;
    vx_VkDeviceAddress inst_addr;
    uint32_t max_instances;
} vx_vk_tlas_slot;

typedef struct vx_vk_rt_inst_in {
    const float* transform;
    uint32_t custom_index;
    uint8_t mask;
    uint32_t sbt_offset;
    uint32_t blas_handle;
} vx_vk_rt_inst_in;

typedef struct vx_vk_ctx {
    void* lib;
    vx_VkInstance instance;
    vx_VkPhysicalDevice phys;
    vx_VkDevice device;
    vx_VkQueue queue;
    uint32_t queue_family;
    vx_VkCommandPool cmd_pool;
    vx_VkCommandBuffer xfer_cmd;
    vx_VkDescriptorSetLayout bindless_layout;
    vx_VkDescriptorPool bindless_pool;
    vx_VkDescriptorSet bindless_set;
    vx_VkPipelineLayout global_layout;

    /* Command lists + submission timeline */
    vx_vk_cmdlist lists[VX_VK_MAX_LISTS];
    vx_vk_batch batches[VX_VK_MAX_BATCHES];
    uint64_t submitted_value;
    uint64_t completed_value;

    /* Optional features (set at device creation) */
    bool has_multi_draw_indirect;
    bool has_indirect_count;
    bool has_bc;
    bool has_astc;
    bool has_timestamps;
    bool has_debug_utils;
    float timestamp_period;
    uint32_t max_samples;
    vx_vk_query_slot query_sets[VX_VK_MAX_QUERY_SETS];

    char device_name[256];
    uint32_t max_tex_2d;
    bool has_ray_query;
    bool has_rt_pipeline;
    bool has_accel_struct;
    bool has_deferred_host;
    bool has_dynamic_rendering;
    bool has_swapchain_ext;
    bool has_bindless;
    bool has_bda;
    uint32_t rt_handle_size;
    uint32_t rt_handle_align;
    uint32_t rt_base_align;
    uint32_t rt_max_recursion;

    /* Swapchain state */
    vx_VkSurfaceKHR surface;
    void* metal_layer; /* macOS: retained CAMetalLayer backing `surface` */
    void* metal_view;  /* macOS: retained NSView the layer is attached to */
    vx_VkSwapchainKHR swapchain;
    vx_VkImage swap_images[8];
    vx_VkImageView swap_views[8];
    uint32_t swap_img_count;
    uint32_t swap_format;
    bool swap_transparent;
    uint32_t swap_present_mode;
    uint32_t swap_w;
    uint32_t swap_h;
    uint32_t cur_swap_idx;
    bool has_acquired_swap;
    /* Acquire semaphores are a ring reused once the submission that waited on them finished;
     * render-done semaphores are per swapchain image (the presentation engine consumes them). */
    vx_VkSemaphore acquire_sems[9];
    uint64_t acquire_vals[9];
    uint32_t acquire_ring;
    int32_t pending_acquire;    /* index into acquire_sems not yet waited on, or -1 */
    vx_VkSemaphore render_done_sems[8];

    vx_VkPhysicalDeviceMemoryProperties mem_props;
    vx_vk_buf_slot buffers[VX_VK_MAX_RES];
    uint32_t buf_count;
    vx_vk_tex_slot textures[VX_VK_MAX_RES];
    uint32_t tex_count;
    vx_vk_smp_slot samplers[VX_VK_MAX_RES];
    uint32_t smp_count;
    vx_vk_pipe_slot pipes[VX_VK_MAX_RES];
    uint32_t pipe_count;
    vx_vk_blas_slot blases[VX_VK_MAX_RES];
    uint32_t blas_count;
    vx_vk_tlas_slot tlases[VX_VK_MAX_RES];
    uint32_t tlas_count;

    /* Core Vulkan function pointers */
    void* (*vkGetInstanceProcAddr)(vx_VkInstance, const char*);
    vx_VkResult (*vkEnumerateInstanceExtensionProperties)(const char*, uint32_t*, vx_VkExtensionProperties*);
    vx_VkResult (*vkCreateInstance)(const vx_VkInstanceCreateInfo*, const void*, vx_VkInstance*);
    void (*vkDestroyInstance)(vx_VkInstance, const void*);
    vx_VkResult (*vkEnumeratePhysicalDevices)(vx_VkInstance, uint32_t*, vx_VkPhysicalDevice*);
    void (*vkGetPhysicalDeviceProperties)(vx_VkPhysicalDevice, vx_VkPhysicalDeviceProperties*);
    void (*vkGetPhysicalDeviceProperties2)(vx_VkPhysicalDevice, vx_VkPhysicalDeviceProperties2*);
    void (*vkGetPhysicalDeviceMemoryProperties)(vx_VkPhysicalDevice, vx_VkPhysicalDeviceMemoryProperties*);
    void (*vkGetPhysicalDeviceQueueFamilyProperties)(vx_VkPhysicalDevice, uint32_t*, vx_VkQueueFamilyProperties*);
    vx_VkResult (*vkEnumerateDeviceExtensionProperties)(vx_VkPhysicalDevice, const char*, uint32_t*, vx_VkExtensionProperties*);
    vx_VkResult (*vkCreateDevice)(vx_VkPhysicalDevice, const vx_VkDeviceCreateInfo*, const void*, vx_VkDevice*);
    void (*vkDestroyDevice)(vx_VkDevice, const void*);
    void (*vkGetDeviceQueue)(vx_VkDevice, uint32_t, uint32_t, vx_VkQueue*);
    vx_VkResult (*vkDeviceWaitIdle)(vx_VkDevice);
    vx_VkResult (*vkQueueSubmit)(vx_VkQueue, uint32_t, const vx_VkSubmitInfo*, vx_VkFence);
    vx_VkResult (*vkQueueWaitIdle)(vx_VkQueue);
    vx_VkResult (*vkCreateCommandPool)(vx_VkDevice, const vx_VkCommandPoolCreateInfo*, const void*, vx_VkCommandPool*);
    void (*vkDestroyCommandPool)(vx_VkDevice, vx_VkCommandPool, const void*);
    vx_VkResult (*vkAllocateCommandBuffers)(vx_VkDevice, const vx_VkCommandBufferAllocateInfo*, vx_VkCommandBuffer*);
    vx_VkResult (*vkBeginCommandBuffer)(vx_VkCommandBuffer, const vx_VkCommandBufferBeginInfo*);
    vx_VkResult (*vkEndCommandBuffer)(vx_VkCommandBuffer);
    vx_VkResult (*vkResetCommandBuffer)(vx_VkCommandBuffer, vx_VkFlags);
    vx_VkResult (*vkCreateBuffer)(vx_VkDevice, const vx_VkBufferCreateInfo*, const void*, vx_VkBuffer*);
    void (*vkDestroyBuffer)(vx_VkDevice, vx_VkBuffer, const void*);
    void (*vkGetBufferMemoryRequirements)(vx_VkDevice, vx_VkBuffer, vx_VkMemoryRequirements*);
    vx_VkDeviceAddress (*vkGetBufferDeviceAddress)(vx_VkDevice, const vx_VkBufferDeviceAddressInfo*);
    vx_VkResult (*vkCreateImage)(vx_VkDevice, const vx_VkImageCreateInfo*, const void*, vx_VkImage*);
    void (*vkDestroyImage)(vx_VkDevice, vx_VkImage, const void*);
    void (*vkGetImageMemoryRequirements)(vx_VkDevice, vx_VkImage, vx_VkMemoryRequirements*);
    vx_VkResult (*vkBindImageMemory)(vx_VkDevice, vx_VkImage, vx_VkDeviceMemory, vx_VkDeviceSize);
    vx_VkResult (*vkCreateImageView)(vx_VkDevice, const vx_VkImageViewCreateInfo*, const void*, vx_VkImageView*);
    void (*vkDestroyImageView)(vx_VkDevice, vx_VkImageView, const void*);
    vx_VkResult (*vkAllocateMemory)(vx_VkDevice, const vx_VkMemoryAllocateInfo*, const void*, vx_VkDeviceMemory*);
    void (*vkFreeMemory)(vx_VkDevice, vx_VkDeviceMemory, const void*);
    vx_VkResult (*vkBindBufferMemory)(vx_VkDevice, vx_VkBuffer, vx_VkDeviceMemory, vx_VkDeviceSize);
    vx_VkResult (*vkMapMemory)(vx_VkDevice, vx_VkDeviceMemory, vx_VkDeviceSize, vx_VkDeviceSize, vx_VkFlags, void**);
    void (*vkUnmapMemory)(vx_VkDevice, vx_VkDeviceMemory);
    vx_VkResult (*vkCreateSampler)(vx_VkDevice, const vx_VkSamplerCreateInfo*, const void*, vx_VkSampler*);
    void (*vkDestroySampler)(vx_VkDevice, vx_VkSampler, const void*);
    vx_VkResult (*vkCreateDescriptorSetLayout)(vx_VkDevice, const vx_VkDescriptorSetLayoutCreateInfo*, const void*, vx_VkDescriptorSetLayout*);
    void (*vkDestroyDescriptorSetLayout)(vx_VkDevice, vx_VkDescriptorSetLayout, const void*);
    vx_VkResult (*vkCreateDescriptorPool)(vx_VkDevice, const vx_VkDescriptorPoolCreateInfo*, const void*, vx_VkDescriptorPool*);
    void (*vkDestroyDescriptorPool)(vx_VkDevice, vx_VkDescriptorPool, const void*);
    vx_VkResult (*vkAllocateDescriptorSets)(vx_VkDevice, const vx_VkDescriptorSetAllocateInfo*, vx_VkDescriptorSet*);
    void (*vkUpdateDescriptorSets)(vx_VkDevice, uint32_t, const vx_VkWriteDescriptorSet*, uint32_t, const void*);
    vx_VkResult (*vkCreateShaderModule)(vx_VkDevice, const vx_VkShaderModuleCreateInfo*, const void*, vx_VkShaderModule*);
    void (*vkDestroyShaderModule)(vx_VkDevice, vx_VkShaderModule, const void*);
    vx_VkResult (*vkCreatePipelineLayout)(vx_VkDevice, const vx_VkPipelineLayoutCreateInfo*, const void*, vx_VkPipelineLayout*);
    void (*vkDestroyPipelineLayout)(vx_VkDevice, vx_VkPipelineLayout, const void*);
    vx_VkResult (*vkCreateComputePipelines)(vx_VkDevice, uint64_t, uint32_t, const vx_VkComputePipelineCreateInfo*, const void*, vx_VkPipeline*);
    vx_VkResult (*vkCreateGraphicsPipelines)(vx_VkDevice, uint64_t, uint32_t, const vx_VkGraphicsPipelineCreateInfo*, const void*, vx_VkPipeline*);
    void (*vkDestroyPipeline)(vx_VkDevice, vx_VkPipeline, const void*);
    void (*vkCmdBindPipeline)(vx_VkCommandBuffer, uint32_t, vx_VkPipeline);
    void (*vkCmdBindDescriptorSets)(vx_VkCommandBuffer, uint32_t, vx_VkPipelineLayout, uint32_t, uint32_t, const vx_VkDescriptorSet*, uint32_t, const uint32_t*);
    void (*vkCmdPushConstants)(vx_VkCommandBuffer, vx_VkPipelineLayout, vx_VkFlags, uint32_t, uint32_t, const void*);
    void (*vkCmdDispatch)(vx_VkCommandBuffer, uint32_t, uint32_t, uint32_t);
    void (*vkCmdCopyBuffer)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkBuffer, uint32_t, const vx_VkBufferCopy*);
    void (*vkCmdCopyBufferToImage)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkImage, uint32_t, uint32_t, const vx_VkBufferImageCopy*);
    void (*vkCmdCopyImageToBuffer)(vx_VkCommandBuffer, vx_VkImage, uint32_t, vx_VkBuffer, uint32_t, const vx_VkBufferImageCopy*);
    void (*vkCmdDraw)(vx_VkCommandBuffer, uint32_t, uint32_t, uint32_t, uint32_t);
    void (*vkCmdDrawIndexed)(vx_VkCommandBuffer, uint32_t, uint32_t, uint32_t, int32_t, uint32_t);
    void (*vkCmdBindVertexBuffers)(vx_VkCommandBuffer, uint32_t, uint32_t, const vx_VkBuffer*, const vx_VkDeviceSize*);
    void (*vkCmdBindIndexBuffer)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize, uint32_t);
    void (*vkCmdSetViewport)(vx_VkCommandBuffer, uint32_t, uint32_t, const vx_VkViewport*);
    void (*vkCmdSetScissor)(vx_VkCommandBuffer, uint32_t, uint32_t, const vx_VkRect2D*);
    void (*vkCmdPipelineBarrier)(vx_VkCommandBuffer, vx_VkFlags, vx_VkFlags, vx_VkFlags, uint32_t, const vx_VkMemoryBarrier*, uint32_t, const void*, uint32_t, const vx_VkImageMemoryBarrier*);
    void (*vkCmdBeginRendering)(vx_VkCommandBuffer, const vx_VkRenderingInfo*);
    void (*vkCmdEndRendering)(vx_VkCommandBuffer);
    vx_VkResult (*vkCreateSemaphore)(vx_VkDevice, const vx_VkSemaphoreCreateInfo*, const void*, vx_VkSemaphore*);
    void (*vkDestroySemaphore)(vx_VkDevice, vx_VkSemaphore, const void*);
    /* WSI / Swapchain extensions */
    vx_VkResult (*vkCreateXlibSurfaceKHR)(vx_VkInstance, const vx_VkXlibSurfaceCreateInfoKHR*, const void*, vx_VkSurfaceKHR*);
    vx_VkResult (*vkCreateWaylandSurfaceKHR)(vx_VkInstance, const vx_VkWaylandSurfaceCreateInfoKHR*, const void*, vx_VkSurfaceKHR*);
    vx_VkResult (*vkCreateWin32SurfaceKHR)(vx_VkInstance, const vx_VkWin32SurfaceCreateInfoKHR*, const void*, vx_VkSurfaceKHR*);
    vx_VkResult (*vkCreateMetalSurfaceEXT)(vx_VkInstance, const vx_VkMetalSurfaceCreateInfoEXT*, const void*, vx_VkSurfaceKHR*);
    void (*vkDestroySurfaceKHR)(vx_VkInstance, vx_VkSurfaceKHR, const void*);
    vx_VkResult (*vkGetPhysicalDeviceSurfaceCapabilitiesKHR)(vx_VkPhysicalDevice, vx_VkSurfaceKHR, vx_VkSurfaceCapabilitiesKHR*);
    vx_VkResult (*vkGetPhysicalDeviceSurfaceFormatsKHR)(vx_VkPhysicalDevice, vx_VkSurfaceKHR, uint32_t*, vx_VkSurfaceFormatKHR*);
    vx_VkResult (*vkGetPhysicalDeviceSurfacePresentModesKHR)(vx_VkPhysicalDevice, vx_VkSurfaceKHR, uint32_t*, uint32_t*);
    vx_VkResult (*vkCreateSwapchainKHR)(vx_VkDevice, const vx_VkSwapchainCreateInfoKHR*, const void*, vx_VkSwapchainKHR*);
    void (*vkDestroySwapchainKHR)(vx_VkDevice, vx_VkSwapchainKHR, const void*);
    vx_VkResult (*vkGetSwapchainImagesKHR)(vx_VkDevice, vx_VkSwapchainKHR, uint32_t*, vx_VkImage*);
    vx_VkResult (*vkAcquireNextImageKHR)(vx_VkDevice, vx_VkSwapchainKHR, uint64_t, vx_VkSemaphore, vx_VkFence, uint32_t*);
    vx_VkResult (*vkQueuePresentKHR)(vx_VkQueue, const vx_VkPresentInfoKHR*);
    /* Hardware Raytracing extensions */
    vx_VkResult (*vkCreateAccelerationStructureKHR)(vx_VkDevice, const vx_VkAccelerationStructureCreateInfoKHR*, const void*, vx_VkAccelerationStructureKHR*);
    void (*vkDestroyAccelerationStructureKHR)(vx_VkDevice, vx_VkAccelerationStructureKHR, const void*);
    void (*vkGetAccelerationStructureBuildSizesKHR)(vx_VkDevice, uint32_t, const vx_VkAccelerationStructureBuildGeometryInfoKHR*, const uint32_t*, vx_VkAccelerationStructureBuildSizesInfoKHR*);
    vx_VkDeviceAddress (*vkGetAccelerationStructureDeviceAddressKHR)(vx_VkDevice, const vx_VkAccelerationStructureDeviceAddressInfoKHR*);
    void (*vkCmdBuildAccelerationStructuresKHR)(vx_VkCommandBuffer, uint32_t, const vx_VkAccelerationStructureBuildGeometryInfoKHR*, const vx_VkAccelerationStructureBuildRangeInfoKHR* const*);
    vx_VkResult (*vkCreateRayTracingPipelinesKHR)(vx_VkDevice, uint64_t, uint64_t, uint32_t, const vx_VkRayTracingPipelineCreateInfoKHR*, const void*, vx_VkPipeline*);
    vx_VkResult (*vkGetRayTracingShaderGroupHandlesKHR)(vx_VkDevice, vx_VkPipeline, uint32_t, uint32_t, size_t, void*);
    void (*vkCmdTraceRaysKHR)(vx_VkCommandBuffer, const vx_VkStridedDeviceAddressRegionKHR*, const vx_VkStridedDeviceAddressRegionKHR*, const vx_VkStridedDeviceAddressRegionKHR*, const vx_VkStridedDeviceAddressRegionKHR*, uint32_t, uint32_t, uint32_t);
    /* Fences, queries, indirect, copies, debug labels */
    void (*vkGetPhysicalDeviceFeatures)(vx_VkPhysicalDevice, vx_VkPhysicalDeviceFeatures*);
    void (*vkGetPhysicalDeviceFormatProperties)(vx_VkPhysicalDevice, uint32_t, vx_VkFormatProperties*);
    void (*vkGetPhysicalDeviceFeatures2)(vx_VkPhysicalDevice, vx_VkPhysicalDeviceFeatures2*);
    vx_VkResult (*vkEnumerateInstanceLayerProperties)(uint32_t*, vx_VkLayerProperties*);
    vx_VkResult (*vkCreateFence)(vx_VkDevice, const vx_VkFenceCreateInfo*, const void*, vx_VkFence*);
    void (*vkDestroyFence)(vx_VkDevice, vx_VkFence, const void*);
    vx_VkResult (*vkResetFences)(vx_VkDevice, uint32_t, const vx_VkFence*);
    vx_VkResult (*vkGetFenceStatus)(vx_VkDevice, vx_VkFence);
    vx_VkResult (*vkWaitForFences)(vx_VkDevice, uint32_t, const vx_VkFence*, vx_VkBool32, uint64_t);
    vx_VkResult (*vkResetCommandPool)(vx_VkDevice, vx_VkCommandPool, vx_VkFlags);
    vx_VkResult (*vkCreateQueryPool)(vx_VkDevice, const vx_VkQueryPoolCreateInfo*, const void*, vx_VkQueryPool*);
    void (*vkDestroyQueryPool)(vx_VkDevice, vx_VkQueryPool, const void*);
    vx_VkResult (*vkGetQueryPoolResults)(vx_VkDevice, vx_VkQueryPool, uint32_t, uint32_t, size_t, void*, vx_VkDeviceSize, vx_VkFlags);
    void (*vkCmdResetQueryPool)(vx_VkCommandBuffer, vx_VkQueryPool, uint32_t, uint32_t);
    void (*vkCmdWriteTimestamp)(vx_VkCommandBuffer, vx_VkFlags, vx_VkQueryPool, uint32_t);
    void (*vkCmdDrawIndirect)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize, uint32_t, uint32_t);
    void (*vkCmdDrawIndexedIndirect)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize, uint32_t, uint32_t);
    void (*vkCmdDrawIndirectCount)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize, vx_VkBuffer, vx_VkDeviceSize, uint32_t, uint32_t);
    void (*vkCmdDrawIndexedIndirectCount)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize, vx_VkBuffer, vx_VkDeviceSize, uint32_t, uint32_t);
    void (*vkCmdDispatchIndirect)(vx_VkCommandBuffer, vx_VkBuffer, vx_VkDeviceSize);
    void (*vkCmdCopyImage)(vx_VkCommandBuffer, vx_VkImage, uint32_t, vx_VkImage, uint32_t, uint32_t, const vx_VkImageCopy*);
    void (*vkCmdBlitImage)(vx_VkCommandBuffer, vx_VkImage, uint32_t, vx_VkImage, uint32_t, uint32_t, const vx_VkImageBlit*, uint32_t);
    void (*vkCmdSetStencilReference)(vx_VkCommandBuffer, vx_VkFlags, uint32_t);
    void (*vkCmdBeginDebugUtilsLabelEXT)(vx_VkCommandBuffer, const vx_VkDebugUtilsLabelEXT*);
    void (*vkCmdEndDebugUtilsLabelEXT)(vx_VkCommandBuffer);
    void (*vkCmdInsertDebugUtilsLabelEXT)(vx_VkCommandBuffer, const vx_VkDebugUtilsLabelEXT*);
} vx_vk_ctx;

static inline bool vx_vk_load_inst(vx_vk_ctx* c, void* dst, const char* name) {
    void* p = c->vkGetInstanceProcAddr(c->instance, name);
    if (!p) return false;
    memcpy(dst, &p, sizeof(void*));
    return true;
}

static inline uint32_t vx_vk_find_mem_type(const vx_vk_ctx* c, uint32_t type_bits, vx_VkFlags props) {
    for (uint32_t i = 0; i < c->mem_props.memoryTypeCount; i++) {
        if ((type_bits & (1u << i)) && ((c->mem_props.memoryTypes[i].propertyFlags & props) == props)) {
            return i;
        }
    }
    return 0;
}

static inline uint32_t vx_vk_pack(uint32_t idx1, uint32_t gen) {
    return ((gen & 0xFFu) << 24) | (idx1 & 0x00FFFFFFu);
}

/* Format table indexed by `gpu.backend.format_code`: Vulkan format, bytes per block, block size. */
typedef struct vx_vk_fmt_desc { uint32_t vk; uint32_t bytes; uint32_t block; } vx_vk_fmt_desc;
#define VX_VK_FMT_COUNT 30u
static const vx_vk_fmt_desc vx_vk_fmt_table[VX_VK_FMT_COUNT] = {
    { VX_VK_FORMAT_R8G8B8A8_UNORM, 4, 1 },          /*  0 RGBA8_UNorm */
    { VX_VK_FORMAT_R8G8B8A8_SRGB, 4, 1 },           /*  1 RGBA8_sRGB */
    { VX_VK_FORMAT_B8G8R8A8_UNORM, 4, 1 },          /*  2 BGRA8_UNorm */
    { VX_VK_FORMAT_R16G16B16A16_SFLOAT, 8, 1 },     /*  3 RGBA16_Float */
    { VX_VK_FORMAT_R32G32B32A32_SFLOAT, 16, 1 },    /*  4 RGBA32_Float */
    { VX_VK_FORMAT_R32_SFLOAT, 4, 1 },              /*  5 R32_Float */
    { VX_VK_FORMAT_R16G16_SFLOAT, 4, 1 },           /*  6 RG16_Float */
    { VX_VK_FORMAT_D32_SFLOAT, 4, 1 },              /*  7 Depth32_Float */
    { VX_VK_FORMAT_D24_UNORM_S8_UINT, 4, 1 },       /*  8 Depth24_Stencil8 */
    { VX_VK_FORMAT_R8_UNORM, 1, 1 },                /*  9 R8_UNorm */
    { VX_VK_FORMAT_R8G8_UNORM, 2, 1 },              /* 10 RG8_UNorm */
    { VX_VK_FORMAT_R16_SFLOAT, 2, 1 },              /* 11 R16_Float */
    { VX_VK_FORMAT_R32_UINT, 4, 1 },                /* 12 R32_Uint */
    { VX_VK_FORMAT_R32G32_SFLOAT, 8, 1 },           /* 13 RG32_Float */
    { VX_VK_FORMAT_B10G11R11_UFLOAT_PACK32, 4, 1 }, /* 14 R11G11B10_Float */
    { VX_VK_FORMAT_A2B10G10R10_UNORM_PACK32, 4, 1 },/* 15 RGB10A2_UNorm */
    { VX_VK_FORMAT_B8G8R8A8_SRGB, 4, 1 },           /* 16 BGRA8_sRGB */
    { VX_VK_FORMAT_D16_UNORM, 2, 1 },               /* 17 Depth16_UNorm */
    { VX_VK_FORMAT_D32_SFLOAT_S8_UINT, 8, 1 },      /* 18 Depth32_Float_Stencil8 */
    { VX_VK_FORMAT_BC1_RGBA_UNORM_BLOCK, 8, 4 },    /* 19 BC1_UNorm */
    { VX_VK_FORMAT_BC1_RGBA_SRGB_BLOCK, 8, 4 },     /* 20 BC1_sRGB */
    { VX_VK_FORMAT_BC3_UNORM_BLOCK, 16, 4 },        /* 21 BC3_UNorm */
    { VX_VK_FORMAT_BC3_SRGB_BLOCK, 16, 4 },         /* 22 BC3_sRGB */
    { VX_VK_FORMAT_BC4_UNORM_BLOCK, 8, 4 },         /* 23 BC4_UNorm */
    { VX_VK_FORMAT_BC5_UNORM_BLOCK, 16, 4 },        /* 24 BC5_UNorm */
    { VX_VK_FORMAT_BC6H_UFLOAT_BLOCK, 16, 4 },      /* 25 BC6H_UFloat */
    { VX_VK_FORMAT_BC7_UNORM_BLOCK, 16, 4 },        /* 26 BC7_UNorm */
    { VX_VK_FORMAT_BC7_SRGB_BLOCK, 16, 4 },         /* 27 BC7_sRGB */
    { VX_VK_FORMAT_ASTC_4x4_UNORM_BLOCK, 16, 4 },   /* 28 ASTC4x4_UNorm */
    { VX_VK_FORMAT_ASTC_4x4_SRGB_BLOCK, 16, 4 },    /* 29 ASTC4x4_sRGB */
};

static inline uint32_t vx_vk_fmt_from_enum(uint32_t f) {
    return f < VX_VK_FMT_COUNT ? vx_vk_fmt_table[f].vk : VX_VK_FORMAT_R8G8B8A8_UNORM;
}

static inline uint32_t vx_vk_bpp_from_enum(uint32_t f) {
    return f < VX_VK_FMT_COUNT ? vx_vk_fmt_table[f].bytes : 4u;
}

static inline uint32_t vx_vk_block_from_enum(uint32_t f) {
    return f < VX_VK_FMT_COUNT ? vx_vk_fmt_table[f].block : 1u;
}

static inline bool vx_vk_fmt_is_depth(uint32_t f) {
    return f == 7 || f == 8 || f == 17 || f == 18;
}

static inline bool vx_vk_fmt_has_stencil(uint32_t f) {
    return f == 8 || f == 18;
}

static inline bool vx_vk_fmt_is_bc(uint32_t f) { return f >= 19 && f <= 27; }
static inline bool vx_vk_fmt_is_astc(uint32_t f) { return f == 28 || f == 29; }

/* Full aspect mask: COLOR, DEPTH, or DEPTH | STENCIL. */
static inline uint32_t vx_vk_aspect_from_enum(uint32_t f) {
    if (vx_vk_fmt_has_stencil(f)) return 2u | 4u;
    if (vx_vk_fmt_is_depth(f)) return 2u;
    return 1u;
}

static inline void vx_vk_one_shot_begin(vx_vk_ctx* c) {
    c->vkResetCommandBuffer(c->xfer_cmd, 0);
    vx_VkCommandBufferBeginInfo bi = { VX_VK_STRUCTURE_TYPE_CMD_BUF_BEGIN_INFO, NULL, 1u, NULL };
    c->vkBeginCommandBuffer(c->xfer_cmd, &bi);
}

static inline void vx_vk_one_shot_end(vx_vk_ctx* c) {
    c->vkEndCommandBuffer(c->xfer_cmd);
    vx_VkSubmitInfo si = {0};
    si.sType = VX_VK_STRUCTURE_TYPE_SUBMIT_INFO;
    si.commandBufferCount = 1;
    si.pCommandBuffers = &c->xfer_cmd;
    c->vkQueueSubmit(c->queue, 1, &si, 0);
    c->vkQueueWaitIdle(c->queue);
}

static inline void vx_vk_transition_image(vx_vk_ctx* c, vx_VkCommandBuffer cb, vx_VkImage img, uint32_t aspect, uint32_t old_l, uint32_t new_l) {
    if (old_l == new_l) return;
    vx_VkImageMemoryBarrier bar = {0};
    bar.sType = VX_VK_STRUCTURE_TYPE_IMAGE_MEM_BARRIER;
    bar.srcAccessMask = 0x00018000u; /* MEMORY_READ | MEMORY_WRITE */
    bar.dstAccessMask = 0x00018000u;
    bar.oldLayout = old_l;
    bar.newLayout = new_l;
    bar.srcQueueFamilyIndex = 0xFFFFFFFFu;
    bar.dstQueueFamilyIndex = 0xFFFFFFFFu;
    bar.image = img;
    bar.subresourceRange.aspectMask = aspect;
    bar.subresourceRange.levelCount = 0xFFFFFFFFu; /* VK_REMAINING_MIP_LEVELS */
    bar.subresourceRange.layerCount = 0xFFFFFFFFu; /* VK_REMAINING_ARRAY_LAYERS */
    c->vkCmdPipelineBarrier(cb, 0x00010000u /* ALL_COMMANDS */, 0x00010000u /* ALL_COMMANDS */, 0, 0, NULL, 0, NULL, 1, &bar);
}

static inline bool vx_vk_alloc_raw_buf(vx_vk_ctx* c, size_t size, vx_VkFlags usage, vx_VkFlags mem_props, bool need_bda, vx_VkBuffer* out_buf, vx_VkDeviceMemory* out_mem, vx_VkDeviceAddress* out_addr) {
    size_t sz = size > 0 ? size : 16;
    vx_VkBufferCreateInfo bci = {0};
    bci.sType = VX_VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.size = (vx_VkDeviceSize)sz;
    bci.usage = usage | (need_bda ? VX_VK_BUFFER_USAGE_SHADER_DEV_ADDR : 0u);
    if (c->vkCreateBuffer(c->device, &bci, NULL, out_buf) != VX_VK_SUCCESS) return false;
    vx_VkMemoryRequirements req;
    c->vkGetBufferMemoryRequirements(c->device, *out_buf, &req);
    vx_VkMemoryAllocateFlagsInfo afi = { VX_VK_STRUCTURE_TYPE_MEM_ALLOC_FLAGS_INFO, NULL, 0x2u /* DEVICE_ADDRESS_BIT */, 0 };
    vx_VkMemoryAllocateInfo mai = {0};
    mai.sType = VX_VK_STRUCTURE_TYPE_MEMORY_ALLOC_INFO;
    mai.pNext = need_bda ? (const void*)&afi : NULL;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = vx_vk_find_mem_type(c, req.memoryTypeBits, mem_props);
    if (c->vkAllocateMemory(c->device, &mai, NULL, out_mem) != VX_VK_SUCCESS) {
        c->vkDestroyBuffer(c->device, *out_buf, NULL);
        *out_buf = 0;
        return false;
    }
    c->vkBindBufferMemory(c->device, *out_buf, *out_mem, 0);
    if (out_addr) {
        if (need_bda && c->vkGetBufferDeviceAddress) {
            vx_VkBufferDeviceAddressInfo ai = { VX_VK_STRUCTURE_TYPE_BUF_DEV_ADDR_INFO, NULL, *out_buf };
            *out_addr = c->vkGetBufferDeviceAddress(c->device, &ai);
        } else {
            *out_addr = 0;
        }
    }
    return true;
}

#define VX_VK_MAX_ADAPTERS 16u

typedef struct vx_vk_adapter {
    char name[256];
    uint32_t type;      /* VkPhysicalDeviceType: 1 integrated, 2 discrete, 3 virtual, 4 CPU */
    uint64_t vram_bytes; /* total size of the device-local memory heaps */
} vx_vk_adapter;

typedef struct vx_vk_adapter_list {
    uint32_t count;
    vx_vk_adapter adapters[VX_VK_MAX_ADAPTERS];
} vx_vk_adapter_list;

/* With `list`, only describes the physical devices: fills it and returns NULL. An `adapter_idx`
 * past the last device fails; -1 picks one by `power_pref`. */
static inline vx_vk_ctx* vx_vk_open(uint32_t power_pref, int32_t adapter_idx, bool validation, vx_vk_adapter_list* list) {
    vx_vk_ctx* c = (vx_vk_ctx*)calloc(1, sizeof(vx_vk_ctx));
    if (!c) return NULL;

#if defined(_WIN32)
    HMODULE lib = LoadLibraryA("vulkan-1.dll");
    c->lib = (void*)lib;
    if (lib) {
        FARPROC gp = GetProcAddress(lib, "vkGetInstanceProcAddr");
        memcpy(&c->vkGetInstanceProcAddr, &gp, sizeof(void*));
    }
#elif defined(__APPLE__)
    /* A MoltenVK shipped with the program wins (`vmm build` copies it next to the executable; `.app`
     * bundles keep it in Contents/Frameworks). Otherwise prefer the system Vulkan loader (layers,
     * VK_ICD_FILENAMES), then MoltenVK as the ICD itself. dyld does not search Homebrew prefixes, so
     * try them and $VULKAN_SDK explicitly. */
    c->lib = dlopen("@executable_path/libMoltenVK.dylib", RTLD_LAZY | RTLD_LOCAL);
    if (!c->lib) c->lib = dlopen("@executable_path/../Frameworks/libMoltenVK.dylib", RTLD_LAZY | RTLD_LOCAL);
    static const char* const vk_names[2] = { "libvulkan.1.dylib", "libMoltenVK.dylib" };
    static const char* const vk_dirs[4] = { "", "/opt/homebrew/lib/", "/usr/local/lib/", NULL };
    const char* sdk = getenv("VULKAN_SDK");
    for (int n = 0; n < 2 && !c->lib; n++) {
        if (sdk && sdk[0]) {
            char path[1024];
            snprintf(path, sizeof(path), "%s/lib/%s", sdk, vk_names[n]);
            c->lib = dlopen(path, RTLD_LAZY | RTLD_LOCAL);
        }
        for (int d = 0; vk_dirs[d] && !c->lib; d++) {
            char path[1024];
            snprintf(path, sizeof(path), "%s%s", vk_dirs[d], vk_names[n]);
            c->lib = dlopen(path, RTLD_LAZY | RTLD_LOCAL);
        }
    }
    if (c->lib) {
        void* gp = dlsym(c->lib, "vkGetInstanceProcAddr");
        memcpy(&c->vkGetInstanceProcAddr, &gp, sizeof(void*));
    }
#else
    c->lib = dlopen("libvulkan.so.1", RTLD_LAZY | RTLD_LOCAL);
    if (!c->lib) c->lib = dlopen("libvulkan.so", RTLD_LAZY | RTLD_LOCAL);
    if (c->lib) {
        void* gp = dlsym(c->lib, "vkGetInstanceProcAddr");
        memcpy(&c->vkGetInstanceProcAddr, &gp, sizeof(void*));
    }
#endif

    if (!c->lib || !c->vkGetInstanceProcAddr) { free(c); return NULL; }

    void* p_ci = c->vkGetInstanceProcAddr(NULL, "vkCreateInstance");
    if (!p_ci) { free(c); return NULL; }
    memcpy(&c->vkCreateInstance, &p_ci, sizeof(void*));
    void* p_ei = c->vkGetInstanceProcAddr(NULL, "vkEnumerateInstanceExtensionProperties");
    if (p_ei) memcpy(&c->vkEnumerateInstanceExtensionProperties, &p_ei, sizeof(void*));

    const char* inst_exts[8];
    uint32_t inst_ext_n = 0;
    uint32_t inst_flags = 0;
#if defined(_WIN32)
    bool avail_surf = false, avail_win32 = false;
    if (c->vkEnumerateInstanceExtensionProperties) {
        uint32_t ie_cnt = 0;
        c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, NULL);
        if (ie_cnt > 0) {
            vx_VkExtensionProperties* ies = (vx_VkExtensionProperties*)calloc(ie_cnt, sizeof(vx_VkExtensionProperties));
            if (ies) {
                c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, ies);
                for (uint32_t i = 0; i < ie_cnt; i++) {
                    if (strcmp(ies[i].extensionName, "VK_KHR_surface") == 0) avail_surf = true;
                    if (strcmp(ies[i].extensionName, "VK_KHR_win32_surface") == 0) avail_win32 = true;
                }
                free(ies);
            }
        }
    }
    if (avail_surf)  inst_exts[inst_ext_n++] = "VK_KHR_surface";
    if (avail_win32) inst_exts[inst_ext_n++] = "VK_KHR_win32_surface";
#elif !defined(__APPLE__)
    bool avail_surf = false, avail_xlib = false, avail_wl = false;
    if (c->vkEnumerateInstanceExtensionProperties) {
        uint32_t ie_cnt = 0;
        c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, NULL);
        if (ie_cnt > 0) {
            vx_VkExtensionProperties* ies = (vx_VkExtensionProperties*)calloc(ie_cnt, sizeof(vx_VkExtensionProperties));
            if (ies) {
                c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, ies);
                for (uint32_t i = 0; i < ie_cnt; i++) {
                    if (strcmp(ies[i].extensionName, "VK_KHR_surface") == 0) avail_surf = true;
                    if (strcmp(ies[i].extensionName, "VK_KHR_xlib_surface") == 0) avail_xlib = true;
                    if (strcmp(ies[i].extensionName, "VK_KHR_wayland_surface") == 0) avail_wl = true;
                }
                free(ies);
            }
        }
    }
    if (avail_surf) inst_exts[inst_ext_n++] = "VK_KHR_surface";
    if (avail_xlib) inst_exts[inst_ext_n++] = "VK_KHR_xlib_surface";
    if (avail_wl)   inst_exts[inst_ext_n++] = "VK_KHR_wayland_surface";
#else
    bool avail_surf = false, avail_metal = false, avail_port = false;
    if (c->vkEnumerateInstanceExtensionProperties) {
        uint32_t ie_cnt = 0;
        c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, NULL);
        if (ie_cnt > 0) {
            vx_VkExtensionProperties* ies = (vx_VkExtensionProperties*)calloc(ie_cnt, sizeof(vx_VkExtensionProperties));
            if (ies) {
                c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, ies);
                for (uint32_t i = 0; i < ie_cnt; i++) {
                    if (strcmp(ies[i].extensionName, "VK_KHR_surface") == 0) avail_surf = true;
                    if (strcmp(ies[i].extensionName, "VK_EXT_metal_surface") == 0) avail_metal = true;
                    if (strcmp(ies[i].extensionName, "VK_KHR_portability_enumeration") == 0) avail_port = true;
                }
                free(ies);
            }
        }
    }
    if (avail_surf)  inst_exts[inst_ext_n++] = "VK_KHR_surface";
    if (avail_metal) inst_exts[inst_ext_n++] = "VK_EXT_metal_surface";
    /* MoltenVK is a non-conformant "portability" driver: the loader hides it unless we opt in. */
    if (avail_port) {
        inst_exts[inst_ext_n++] = "VK_KHR_portability_enumeration";
        inst_flags |= VX_VK_INSTANCE_CREATE_ENUMERATE_PORTABILITY_BIT;
    }
#endif

    /* VK_EXT_debug_utils (labels for RenderDoc & co.) on every platform when the loader has it. */
    bool avail_debug_utils = false;
    if (c->vkEnumerateInstanceExtensionProperties) {
        uint32_t ie_cnt = 0;
        c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, NULL);
        vx_VkExtensionProperties* ies = ie_cnt ? (vx_VkExtensionProperties*)calloc(ie_cnt, sizeof(vx_VkExtensionProperties)) : NULL;
        if (ies) {
            c->vkEnumerateInstanceExtensionProperties(NULL, &ie_cnt, ies);
            for (uint32_t i = 0; i < ie_cnt; i++) {
                if (strcmp(ies[i].extensionName, "VK_EXT_debug_utils") == 0) avail_debug_utils = true;
            }
            free(ies);
        }
    }
    if (avail_debug_utils) inst_exts[inst_ext_n++] = "VK_EXT_debug_utils";

    /* DeviceDesc.validation: enable the Khronos validation layer when it is installed. */
    const char* layers[1] = { "VK_LAYER_KHRONOS_validation" };
    uint32_t layer_n = 0;
    if (validation) {
        void* p_el = c->vkGetInstanceProcAddr(NULL, "vkEnumerateInstanceLayerProperties");
        if (p_el) memcpy(&c->vkEnumerateInstanceLayerProperties, &p_el, sizeof(void*));
        if (c->vkEnumerateInstanceLayerProperties) {
            uint32_t lc = 0;
            c->vkEnumerateInstanceLayerProperties(&lc, NULL);
            vx_VkLayerProperties* lps = lc ? (vx_VkLayerProperties*)calloc(lc, sizeof(vx_VkLayerProperties)) : NULL;
            if (lps) {
                c->vkEnumerateInstanceLayerProperties(&lc, lps);
                for (uint32_t i = 0; i < lc; i++) {
                    if (strcmp(lps[i].layerName, layers[0]) == 0) layer_n = 1;
                }
                free(lps);
            }
        }
    }

    vx_VkApplicationInfo app = {0};
    app.sType = VX_VK_STRUCTURE_TYPE_APP_INFO;
    app.pApplicationName = "Vex GPU";
    app.pEngineName = "Vex";
    app.apiVersion = VX_VK_API_VERSION_1_3;

    vx_VkInstanceCreateInfo ici = {0};
    ici.sType = VX_VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
    ici.flags = inst_flags;
    ici.pApplicationInfo = &app;
    ici.enabledExtensionCount = inst_ext_n;
    ici.ppEnabledExtensionNames = inst_ext_n > 0 ? inst_exts : NULL;
    ici.enabledLayerCount = layer_n;
    ici.ppEnabledLayerNames = layer_n > 0 ? layers : NULL;
    if (c->vkCreateInstance(&ici, NULL, &c->instance) != VX_VK_SUCCESS) {
        avail_debug_utils = false;
        ici.flags = 0;
        ici.enabledExtensionCount = 0;
        ici.ppEnabledExtensionNames = NULL;
        ici.enabledLayerCount = 0;
        ici.ppEnabledLayerNames = NULL;
        if (c->vkCreateInstance(&ici, NULL, &c->instance) != VX_VK_SUCCESS) {
            free(c);
            return NULL;
        }
    }

    bool ok = true;
#define VX_VK_REQ(field, name) do { if (!vx_vk_load_inst(c, &c->field, name)) ok = false; } while (0)
    VX_VK_REQ(vkDestroyInstance, "vkDestroyInstance");
    VX_VK_REQ(vkEnumeratePhysicalDevices, "vkEnumeratePhysicalDevices");
    VX_VK_REQ(vkGetPhysicalDeviceProperties, "vkGetPhysicalDeviceProperties");
    VX_VK_REQ(vkGetPhysicalDeviceMemoryProperties, "vkGetPhysicalDeviceMemoryProperties");
    VX_VK_REQ(vkGetPhysicalDeviceQueueFamilyProperties, "vkGetPhysicalDeviceQueueFamilyProperties");
    VX_VK_REQ(vkEnumerateDeviceExtensionProperties, "vkEnumerateDeviceExtensionProperties");
    VX_VK_REQ(vkCreateDevice, "vkCreateDevice");
    VX_VK_REQ(vkDestroyDevice, "vkDestroyDevice");
    VX_VK_REQ(vkGetDeviceQueue, "vkGetDeviceQueue");
    VX_VK_REQ(vkDeviceWaitIdle, "vkDeviceWaitIdle");
    VX_VK_REQ(vkQueueSubmit, "vkQueueSubmit");
    VX_VK_REQ(vkQueueWaitIdle, "vkQueueWaitIdle");
    VX_VK_REQ(vkCreateCommandPool, "vkCreateCommandPool");
    VX_VK_REQ(vkDestroyCommandPool, "vkDestroyCommandPool");
    VX_VK_REQ(vkAllocateCommandBuffers, "vkAllocateCommandBuffers");
    VX_VK_REQ(vkBeginCommandBuffer, "vkBeginCommandBuffer");
    VX_VK_REQ(vkEndCommandBuffer, "vkEndCommandBuffer");
    VX_VK_REQ(vkResetCommandBuffer, "vkResetCommandBuffer");
    VX_VK_REQ(vkCreateBuffer, "vkCreateBuffer");
    VX_VK_REQ(vkDestroyBuffer, "vkDestroyBuffer");
    VX_VK_REQ(vkGetBufferMemoryRequirements, "vkGetBufferMemoryRequirements");
    VX_VK_REQ(vkCreateImage, "vkCreateImage");
    VX_VK_REQ(vkDestroyImage, "vkDestroyImage");
    VX_VK_REQ(vkGetImageMemoryRequirements, "vkGetImageMemoryRequirements");
    VX_VK_REQ(vkBindImageMemory, "vkBindImageMemory");
    VX_VK_REQ(vkCreateImageView, "vkCreateImageView");
    VX_VK_REQ(vkDestroyImageView, "vkDestroyImageView");
    VX_VK_REQ(vkAllocateMemory, "vkAllocateMemory");
    VX_VK_REQ(vkFreeMemory, "vkFreeMemory");
    VX_VK_REQ(vkBindBufferMemory, "vkBindBufferMemory");
    VX_VK_REQ(vkMapMemory, "vkMapMemory");
    VX_VK_REQ(vkUnmapMemory, "vkUnmapMemory");
    VX_VK_REQ(vkCreateSampler, "vkCreateSampler");
    VX_VK_REQ(vkDestroySampler, "vkDestroySampler");
    VX_VK_REQ(vkCreateDescriptorSetLayout, "vkCreateDescriptorSetLayout");
    VX_VK_REQ(vkDestroyDescriptorSetLayout, "vkDestroyDescriptorSetLayout");
    VX_VK_REQ(vkCreateDescriptorPool, "vkCreateDescriptorPool");
    VX_VK_REQ(vkDestroyDescriptorPool, "vkDestroyDescriptorPool");
    VX_VK_REQ(vkAllocateDescriptorSets, "vkAllocateDescriptorSets");
    VX_VK_REQ(vkUpdateDescriptorSets, "vkUpdateDescriptorSets");
    VX_VK_REQ(vkCreateShaderModule, "vkCreateShaderModule");
    VX_VK_REQ(vkDestroyShaderModule, "vkDestroyShaderModule");
    VX_VK_REQ(vkCreatePipelineLayout, "vkCreatePipelineLayout");
    VX_VK_REQ(vkDestroyPipelineLayout, "vkDestroyPipelineLayout");
    VX_VK_REQ(vkCreateComputePipelines, "vkCreateComputePipelines");
    VX_VK_REQ(vkCreateGraphicsPipelines, "vkCreateGraphicsPipelines");
    VX_VK_REQ(vkDestroyPipeline, "vkDestroyPipeline");
    VX_VK_REQ(vkCmdBindPipeline, "vkCmdBindPipeline");
    VX_VK_REQ(vkCmdBindDescriptorSets, "vkCmdBindDescriptorSets");
    VX_VK_REQ(vkCmdPushConstants, "vkCmdPushConstants");
    VX_VK_REQ(vkCmdDispatch, "vkCmdDispatch");
    VX_VK_REQ(vkCmdCopyBuffer, "vkCmdCopyBuffer");
    VX_VK_REQ(vkCmdCopyBufferToImage, "vkCmdCopyBufferToImage");
    VX_VK_REQ(vkCmdCopyImageToBuffer, "vkCmdCopyImageToBuffer");
    VX_VK_REQ(vkCmdDraw, "vkCmdDraw");
    VX_VK_REQ(vkCmdDrawIndexed, "vkCmdDrawIndexed");
    VX_VK_REQ(vkCmdBindVertexBuffers, "vkCmdBindVertexBuffers");
    VX_VK_REQ(vkCmdBindIndexBuffer, "vkCmdBindIndexBuffer");
    VX_VK_REQ(vkCmdSetViewport, "vkCmdSetViewport");
    VX_VK_REQ(vkCmdSetScissor, "vkCmdSetScissor");
    VX_VK_REQ(vkCmdPipelineBarrier, "vkCmdPipelineBarrier");
    VX_VK_REQ(vkCreateSemaphore, "vkCreateSemaphore");
    VX_VK_REQ(vkDestroySemaphore, "vkDestroySemaphore");
    VX_VK_REQ(vkGetPhysicalDeviceFeatures, "vkGetPhysicalDeviceFeatures");
    VX_VK_REQ(vkGetPhysicalDeviceFormatProperties, "vkGetPhysicalDeviceFormatProperties");
    VX_VK_REQ(vkCreateFence, "vkCreateFence");
    VX_VK_REQ(vkDestroyFence, "vkDestroyFence");
    VX_VK_REQ(vkResetFences, "vkResetFences");
    VX_VK_REQ(vkGetFenceStatus, "vkGetFenceStatus");
    VX_VK_REQ(vkWaitForFences, "vkWaitForFences");
    VX_VK_REQ(vkResetCommandPool, "vkResetCommandPool");
    VX_VK_REQ(vkCreateQueryPool, "vkCreateQueryPool");
    VX_VK_REQ(vkDestroyQueryPool, "vkDestroyQueryPool");
    VX_VK_REQ(vkGetQueryPoolResults, "vkGetQueryPoolResults");
    VX_VK_REQ(vkCmdResetQueryPool, "vkCmdResetQueryPool");
    VX_VK_REQ(vkCmdWriteTimestamp, "vkCmdWriteTimestamp");
    VX_VK_REQ(vkCmdDrawIndirect, "vkCmdDrawIndirect");
    VX_VK_REQ(vkCmdDrawIndexedIndirect, "vkCmdDrawIndexedIndirect");
    VX_VK_REQ(vkCmdDispatchIndirect, "vkCmdDispatchIndirect");
    VX_VK_REQ(vkCmdCopyImage, "vkCmdCopyImage");
    VX_VK_REQ(vkCmdBlitImage, "vkCmdBlitImage");
    VX_VK_REQ(vkCmdSetStencilReference, "vkCmdSetStencilReference");
#undef VX_VK_REQ

    /* Optional Vulkan 1.2/1.3 + WSI + Raytracing functions */
    vx_vk_load_inst(c, &c->vkGetPhysicalDeviceProperties2, "vkGetPhysicalDeviceProperties2");
    vx_vk_load_inst(c, &c->vkGetBufferDeviceAddress, "vkGetBufferDeviceAddress");
    vx_vk_load_inst(c, &c->vkCmdBeginRendering, "vkCmdBeginRendering");
    vx_vk_load_inst(c, &c->vkCmdEndRendering, "vkCmdEndRendering");
    vx_vk_load_inst(c, &c->vkCreateXlibSurfaceKHR, "vkCreateXlibSurfaceKHR");
    vx_vk_load_inst(c, &c->vkCreateWaylandSurfaceKHR, "vkCreateWaylandSurfaceKHR");
    vx_vk_load_inst(c, &c->vkCreateWin32SurfaceKHR, "vkCreateWin32SurfaceKHR");
    vx_vk_load_inst(c, &c->vkCreateMetalSurfaceEXT, "vkCreateMetalSurfaceEXT");
    vx_vk_load_inst(c, &c->vkDestroySurfaceKHR, "vkDestroySurfaceKHR");
    vx_vk_load_inst(c, &c->vkGetPhysicalDeviceSurfaceCapabilitiesKHR, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    vx_vk_load_inst(c, &c->vkGetPhysicalDeviceSurfaceFormatsKHR, "vkGetPhysicalDeviceSurfaceFormatsKHR");
    vx_vk_load_inst(c, &c->vkGetPhysicalDeviceSurfacePresentModesKHR, "vkGetPhysicalDeviceSurfacePresentModesKHR");
    vx_vk_load_inst(c, &c->vkCreateSwapchainKHR, "vkCreateSwapchainKHR");
    vx_vk_load_inst(c, &c->vkDestroySwapchainKHR, "vkDestroySwapchainKHR");
    vx_vk_load_inst(c, &c->vkGetSwapchainImagesKHR, "vkGetSwapchainImagesKHR");
    vx_vk_load_inst(c, &c->vkAcquireNextImageKHR, "vkAcquireNextImageKHR");
    vx_vk_load_inst(c, &c->vkQueuePresentKHR, "vkQueuePresentKHR");
    vx_vk_load_inst(c, &c->vkCreateAccelerationStructureKHR, "vkCreateAccelerationStructureKHR");
    vx_vk_load_inst(c, &c->vkDestroyAccelerationStructureKHR, "vkDestroyAccelerationStructureKHR");
    vx_vk_load_inst(c, &c->vkGetAccelerationStructureBuildSizesKHR, "vkGetAccelerationStructureBuildSizesKHR");
    vx_vk_load_inst(c, &c->vkGetAccelerationStructureDeviceAddressKHR, "vkGetAccelerationStructureDeviceAddressKHR");
    vx_vk_load_inst(c, &c->vkCmdBuildAccelerationStructuresKHR, "vkCmdBuildAccelerationStructuresKHR");
    vx_vk_load_inst(c, &c->vkCreateRayTracingPipelinesKHR, "vkCreateRayTracingPipelinesKHR");
    vx_vk_load_inst(c, &c->vkGetRayTracingShaderGroupHandlesKHR, "vkGetRayTracingShaderGroupHandlesKHR");
    vx_vk_load_inst(c, &c->vkCmdTraceRaysKHR, "vkCmdTraceRaysKHR");
    vx_vk_load_inst(c, &c->vkGetPhysicalDeviceFeatures2, "vkGetPhysicalDeviceFeatures2");
    vx_vk_load_inst(c, &c->vkCmdDrawIndirectCount, "vkCmdDrawIndirectCount");
    vx_vk_load_inst(c, &c->vkCmdDrawIndexedIndirectCount, "vkCmdDrawIndexedIndirectCount");
    if (avail_debug_utils) {
        vx_vk_load_inst(c, &c->vkCmdBeginDebugUtilsLabelEXT, "vkCmdBeginDebugUtilsLabelEXT");
        vx_vk_load_inst(c, &c->vkCmdEndDebugUtilsLabelEXT, "vkCmdEndDebugUtilsLabelEXT");
        vx_vk_load_inst(c, &c->vkCmdInsertDebugUtilsLabelEXT, "vkCmdInsertDebugUtilsLabelEXT");
    }
    c->has_debug_utils = c->vkCmdBeginDebugUtilsLabelEXT && c->vkCmdEndDebugUtilsLabelEXT && c->vkCmdInsertDebugUtilsLabelEXT;

    if (!ok) {
        if (c->vkDestroyInstance) c->vkDestroyInstance(c->instance, NULL);
        free(c);
        return NULL;
    }

    uint32_t dev_count = 0;
    c->vkEnumeratePhysicalDevices(c->instance, &dev_count, NULL);
    if (dev_count == 0) { c->vkDestroyInstance(c->instance, NULL); free(c); return NULL; }
    if (dev_count > 16) dev_count = 16;
    vx_VkPhysicalDevice devs[16];
    c->vkEnumeratePhysicalDevices(c->instance, &dev_count, devs);

    if (list) {
        list->count = dev_count;
        for (uint32_t i = 0; i < dev_count; i++) {
            vx_VkPhysicalDeviceProperties p;
            c->vkGetPhysicalDeviceProperties(devs[i], &p);
            vx_VkPhysicalDeviceMemoryProperties mem;
            c->vkGetPhysicalDeviceMemoryProperties(devs[i], &mem);
            vx_vk_adapter* a = &list->adapters[i];
            snprintf(a->name, sizeof(a->name), "%s", p.deviceName);
            a->type = p.deviceType;
            a->vram_bytes = 0;
            for (uint32_t h = 0; h < mem.memoryHeapCount && h < 16; h++) {
                if (mem.memoryHeaps[h].flags & 1u /* DEVICE_LOCAL */) a->vram_bytes += mem.memoryHeaps[h].size;
            }
        }
        c->vkDestroyInstance(c->instance, NULL);
        free(c);
        return NULL;
    }

    uint32_t chosen = 0;
    if (adapter_idx >= 0) {
        if ((uint32_t)adapter_idx >= dev_count) {
            c->vkDestroyInstance(c->instance, NULL);
            free(c);
            return NULL;
        }
        chosen = (uint32_t)adapter_idx;
    } else {
        uint32_t target_type = (power_pref == 1u) ? 1u : 2u;
        for (uint32_t i = 0; i < dev_count; i++) {
            vx_VkPhysicalDeviceProperties p;
            c->vkGetPhysicalDeviceProperties(devs[i], &p);
            if (p.deviceType == target_type) { chosen = i; break; }
        }
    }
    c->phys = devs[chosen];

    vx_VkPhysicalDeviceProperties props;
    c->vkGetPhysicalDeviceProperties(c->phys, &props);
    snprintf(c->device_name, sizeof(c->device_name), "%s", props.deviceName);
    c->max_tex_2d = props.limits.maxImageDimension2D;
    c->timestamp_period = props.limits.timestampPeriod;
    {
        vx_VkFlags counts = props.limits.framebufferColorSampleCounts & props.limits.framebufferDepthSampleCounts;
        c->max_samples = 1;
        for (uint32_t s = 8; s > 1; s >>= 1) {
            if (counts & s) { c->max_samples = s; break; }
        }
    }
    c->vkGetPhysicalDeviceMemoryProperties(c->phys, &c->mem_props);

    /* Probe device extensions */
    bool has_portability_subset = false;
    uint32_t ext_count = 0;
    c->vkEnumerateDeviceExtensionProperties(c->phys, NULL, &ext_count, NULL);
    if (ext_count > 0) {
        vx_VkExtensionProperties* exts = (vx_VkExtensionProperties*)calloc(ext_count, sizeof(vx_VkExtensionProperties));
        if (exts) {
            c->vkEnumerateDeviceExtensionProperties(c->phys, NULL, &ext_count, exts);
            for (uint32_t i = 0; i < ext_count; i++) {
                if (strcmp(exts[i].extensionName, "VK_KHR_swapchain") == 0) c->has_swapchain_ext = true;
                if (strcmp(exts[i].extensionName, "VK_KHR_portability_subset") == 0) has_portability_subset = true;
                if (strcmp(exts[i].extensionName, "VK_KHR_acceleration_structure") == 0) c->has_accel_struct = true;
                if (strcmp(exts[i].extensionName, "VK_KHR_deferred_host_operations") == 0) c->has_deferred_host = true;
                if (strcmp(exts[i].extensionName, "VK_KHR_ray_query") == 0) c->has_ray_query = true;
                if (strcmp(exts[i].extensionName, "VK_KHR_ray_tracing_pipeline") == 0) c->has_rt_pipeline = true;
            }
            free(exts);
        }
    }
    if (!c->has_accel_struct || !c->has_deferred_host) {
        c->has_ray_query = false;
        c->has_rt_pipeline = false;
    }

    if (c->has_rt_pipeline && c->vkGetPhysicalDeviceProperties2) {
        vx_VkPhysicalDeviceRayTracingPipelinePropertiesKHR rtp = {0};
        rtp.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RT_PIPE_PROPS;
        vx_VkPhysicalDeviceProperties2 p2 = {0};
        p2.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_PROPS2;
        p2.pNext = &rtp;
        c->vkGetPhysicalDeviceProperties2(c->phys, &p2);
        c->rt_handle_size = rtp.shaderGroupHandleSize ? rtp.shaderGroupHandleSize : 32u;
        c->rt_handle_align = rtp.shaderGroupHandleAlignment ? rtp.shaderGroupHandleAlignment : 32u;
        c->rt_base_align = rtp.shaderGroupBaseAlignment ? rtp.shaderGroupBaseAlignment : 64u;
        c->rt_max_recursion = rtp.maxRayRecursionDepth ? rtp.maxRayRecursionDepth : 1u;
    }

    uint32_t qf_count = 0;
    c->vkGetPhysicalDeviceQueueFamilyProperties(c->phys, &qf_count, NULL);
    if (qf_count > 16) qf_count = 16;
    vx_VkQueueFamilyProperties qfs[16];
    c->vkGetPhysicalDeviceQueueFamilyProperties(c->phys, &qf_count, qfs);
    c->queue_family = 0;
    for (uint32_t i = 0; i < qf_count; i++) {
        if ((qfs[i].queueFlags & (VX_VK_QUEUE_GRAPHICS_BIT | VX_VK_QUEUE_COMPUTE_BIT)) ==
            (VX_VK_QUEUE_GRAPHICS_BIT | VX_VK_QUEUE_COMPUTE_BIT)) {
            c->queue_family = i;
            break;
        }
    }
    c->has_timestamps = props.limits.timestampComputeAndGraphics &&
        c->queue_family < qf_count && qfs[c->queue_family].timestampValidBits > 0;

    float qprio = 1.0f;
    vx_VkDeviceQueueCreateInfo qci = {0};
    qci.sType = VX_VK_STRUCTURE_TYPE_DEVICE_QUEUE_INFO;
    qci.queueFamilyIndex = c->queue_family;
    qci.queueCount = 1;
    qci.pQueuePriorities = &qprio;

    /* Feature chain: Vulkan 1.3 + Vulkan 1.2 (bindless + BDA) + optional RT */
    vx_VkPhysicalDeviceVulkan13Features f13 = {0};
    f13.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_VK13_FEAT;
    f13.dynamicRendering = 1;
    f13.synchronization2 = 1;

    vx_VkPhysicalDeviceVulkan12Features f12 = {0};
    f12.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_VK12_FEAT;
    f12.descriptorIndexing = 1;
    f12.shaderSampledImageArrayNonUniformIndexing = 1;
    f12.shaderStorageBufferArrayNonUniformIndexing = 1;
    f12.descriptorBindingSampledImageUpdateAfterBind = 1;
    f12.descriptorBindingStorageBufferUpdateAfterBind = 1;
    f12.descriptorBindingStorageImageUpdateAfterBind = 1;
    f12.descriptorBindingUpdateUnusedWhilePending = 1;
    f12.descriptorBindingPartiallyBound = 1;
    f12.runtimeDescriptorArray = 1;
    f12.bufferDeviceAddress = 1;

    /* Optional core features: enable the ones the device supports. */
    vx_VkPhysicalDeviceFeatures avail_feat = {0};
    c->vkGetPhysicalDeviceFeatures(c->phys, &avail_feat);
    vx_VkPhysicalDeviceFeatures en_feat = {0};
    static const uint32_t wanted_feats[] = {
        VX_VK_FEAT_IMAGE_CUBE_ARRAY, VX_VK_FEAT_INDEPENDENT_BLEND, VX_VK_FEAT_MULTI_DRAW_INDIRECT,
        VX_VK_FEAT_DRAW_INDIRECT_FIRST_INST, VX_VK_FEAT_DEPTH_CLAMP, VX_VK_FEAT_FILL_MODE_NON_SOLID,
        VX_VK_FEAT_SAMPLER_ANISOTROPY, VX_VK_FEAT_TEX_COMPRESSION_ASTC_LDR, VX_VK_FEAT_TEX_COMPRESSION_BC,
        VX_VK_FEAT_SHADER_INT64,
        /* What the SPIR-V emitter relies on: buffer writes in every stage, bindless indexing and
         * storage images without a format in the shader. */
        VX_VK_FEAT_VERTEX_STORES, VX_VK_FEAT_FRAGMENT_STORES, VX_VK_FEAT_STORAGE_IMAGE_READ_ANY,
        VX_VK_FEAT_STORAGE_IMAGE_WRITE_ANY, VX_VK_FEAT_SAMPLED_IMAGE_DYN_INDEX,
        VX_VK_FEAT_STORAGE_BUFFER_DYN_INDEX, VX_VK_FEAT_STORAGE_IMAGE_DYN_INDEX
    };
    for (size_t i = 0; i < sizeof(wanted_feats) / sizeof(wanted_feats[0]); i++) {
        en_feat.f[wanted_feats[i]] = avail_feat.f[wanted_feats[i]];
    }
    c->has_multi_draw_indirect = avail_feat.f[VX_VK_FEAT_MULTI_DRAW_INDIRECT] != 0;
    c->has_bc = avail_feat.f[VX_VK_FEAT_TEX_COMPRESSION_BC] != 0;
    c->has_astc = avail_feat.f[VX_VK_FEAT_TEX_COMPRESSION_ASTC_LDR] != 0;
    if (c->vkGetPhysicalDeviceFeatures2 && props.apiVersion >= VX_VK_API_VERSION_1_3) {
        vx_VkPhysicalDeviceVulkan12Features q12 = {0};
        q12.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_VK12_FEAT;
        vx_VkPhysicalDeviceFeatures2 qf2 = {0};
        qf2.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_FEATURES2;
        qf2.pNext = &q12;
        c->vkGetPhysicalDeviceFeatures2(c->phys, &qf2);
        /* Indexing capabilities the SPIR-V emitter may declare. */
        f12.shaderUniformBufferArrayNonUniformIndexing = q12.shaderUniformBufferArrayNonUniformIndexing;
        f12.shaderUniformTexelBufferArrayDynamicIndexing = q12.shaderUniformTexelBufferArrayDynamicIndexing;
        f12.shaderStorageTexelBufferArrayDynamicIndexing = q12.shaderStorageTexelBufferArrayDynamicIndexing;
        f12.shaderUniformTexelBufferArrayNonUniformIndexing = q12.shaderUniformTexelBufferArrayNonUniformIndexing;
        f12.shaderStorageTexelBufferArrayNonUniformIndexing = q12.shaderStorageTexelBufferArrayNonUniformIndexing;
        f12.shaderStorageImageArrayNonUniformIndexing = q12.shaderStorageImageArrayNonUniformIndexing;
        if (q12.drawIndirectCount && c->vkCmdDrawIndirectCount && c->vkCmdDrawIndexedIndirectCount) {
            f12.drawIndirectCount = 1;
            c->has_indirect_count = true;
        }
    }

    vx_VkPhysicalDeviceAccelerationStructureFeaturesKHR fas = {0};
    fas.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_ACCEL_FEAT;
    fas.accelerationStructure = 1;
    fas.descriptorBindingAccelerationStructureUpdateAfterBind = 1;

    vx_VkPhysicalDeviceRayQueryFeaturesKHR frq = {0};
    frq.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RAY_QUERY_FEAT;
    frq.rayQuery = 1;

    vx_VkPhysicalDeviceRayTracingPipelineFeaturesKHR frtp = {0};
    frtp.sType = VX_VK_STRUCTURE_TYPE_PHYSICAL_DEV_RT_PIPE_FEAT;
    frtp.rayTracingPipeline = 1;

    const char* dev_exts[8];
    uint32_t dev_ext_n = 0;
    if (c->has_swapchain_ext) dev_exts[dev_ext_n++] = "VK_KHR_swapchain";
    /* The spec requires enabling VK_KHR_portability_subset whenever a device advertises it (MoltenVK). */
    if (has_portability_subset) dev_exts[dev_ext_n++] = "VK_KHR_portability_subset";
    uint32_t base_ext_n = dev_ext_n;
    if (c->has_ray_query || c->has_rt_pipeline) {
        dev_exts[dev_ext_n++] = "VK_KHR_acceleration_structure";
        dev_exts[dev_ext_n++] = "VK_KHR_deferred_host_operations";
    }
    if (c->has_ray_query) dev_exts[dev_ext_n++] = "VK_KHR_ray_query";
    if (c->has_rt_pipeline) dev_exts[dev_ext_n++] = "VK_KHR_ray_tracing_pipeline";

    void* feat_head = NULL;
    if (props.apiVersion >= VX_VK_API_VERSION_1_3) {
        f13.pNext = &f12;
        void** tail = &f12.pNext;
        if (c->has_ray_query || c->has_rt_pipeline) { *tail = &fas; tail = &fas.pNext; }
        if (c->has_ray_query) { *tail = &frq; tail = &frq.pNext; }
        if (c->has_rt_pipeline) { *tail = &frtp; tail = &frtp.pNext; }
        feat_head = &f13;
    }

    vx_VkDeviceCreateInfo dci = {0};
    dci.sType = VX_VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO;
    dci.pNext = feat_head;
    dci.queueCreateInfoCount = 1;
    dci.pQueueCreateInfos = &qci;
    dci.enabledExtensionCount = dev_ext_n;
    dci.ppEnabledExtensionNames = dev_ext_n > 0 ? dev_exts : NULL;
    dci.pEnabledFeatures = &en_feat;

    if (c->vkCreateDevice(c->phys, &dci, NULL, &c->device) != VX_VK_SUCCESS) {
        /* Fallback without RT extensions if driver rejects RT feature combination */
        c->has_ray_query = false;
        c->has_rt_pipeline = false;
        c->has_accel_struct = false;
        f12.pNext = NULL;
        dci.enabledExtensionCount = base_ext_n;
        if (c->vkCreateDevice(c->phys, &dci, NULL, &c->device) != VX_VK_SUCCESS) {
            c->vkDestroyInstance(c->instance, NULL);
            free(c);
            return NULL;
        }
    }
    c->has_dynamic_rendering = (props.apiVersion >= VX_VK_API_VERSION_1_3);
    c->has_bindless = (props.apiVersion >= VX_VK_API_VERSION_1_3);
    c->has_bda = (props.apiVersion >= VX_VK_API_VERSION_1_3);
    c->vkGetDeviceQueue(c->device, c->queue_family, 0, &c->queue);

    vx_VkCommandPoolCreateInfo cpci = {0};
    cpci.sType = VX_VK_STRUCTURE_TYPE_CMD_POOL_INFO;
    cpci.flags = 2u; /* RESET_COMMAND_BUFFER_BIT */
    cpci.queueFamilyIndex = c->queue_family;
    c->vkCreateCommandPool(c->device, &cpci, NULL, &c->cmd_pool);

    vx_VkCommandBufferAllocateInfo cbai = {0};
    cbai.sType = VX_VK_STRUCTURE_TYPE_CMD_BUF_ALLOC_INFO;
    cbai.commandPool = c->cmd_pool;
    cbai.level = 0;
    cbai.commandBufferCount = 1;
    c->vkAllocateCommandBuffers(c->device, &cbai, &c->xfer_cmd);
    c->pending_acquire = -1;

    /* Global bindless descriptor set (set 0: binding 0=SSBOs, 1=SampledImages (2D or cube per slot),
     * 2=Samplers, [3=TLAS], 4=StorageImages). */
    bool has_tlas_binding = c->has_ray_query || c->has_rt_pipeline;
    vx_VkDescriptorSetLayoutBinding bindings[5] = {
        { 0, VX_VK_DESCRIPTOR_TYPE_STORAGE_BUF,   VX_VK_MAX_RES, VX_VK_SHADER_STAGE_ALL, NULL },
        { 1, VX_VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VX_VK_MAX_RES, VX_VK_SHADER_STAGE_ALL, NULL },
        { 2, VX_VK_DESCRIPTOR_TYPE_SAMPLER,       VX_VK_MAX_RES, VX_VK_SHADER_STAGE_ALL, NULL },
        { 4, VX_VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, VX_VK_MAX_RES, VX_VK_SHADER_STAGE_ALL, NULL },
        { 3, VX_VK_DESCRIPTOR_TYPE_ACCEL_STRUCT,  VX_VK_MAX_RES, VX_VK_SHADER_STAGE_ALL, NULL }
    };
    uint32_t nb = has_tlas_binding ? 5u : 4u;
    vx_VkFlags bflags[5] = {
        0x1u | 0x4u, /* UPDATE_AFTER_BIND | PARTIALLY_BOUND */
        0x1u | 0x4u,
        0x4u,        /* PARTIALLY_BOUND (samplers) */
        0x1u | 0x4u,
        0x1u | 0x4u
    };
    vx_VkDescriptorSetLayoutBindingFlagsCreateInfo bfci = {
        VX_VK_STRUCTURE_TYPE_DESC_SET_BINDING_FLAGS_INFO, NULL, nb, bflags
    };
    vx_VkDescriptorSetLayoutCreateInfo dslci = {0};
    dslci.sType = VX_VK_STRUCTURE_TYPE_DESC_SET_LAYOUT_INFO;
    dslci.pNext = c->has_bindless ? (const void*)&bfci : NULL;
    dslci.flags = c->has_bindless ? 0x2u /* UPDATE_AFTER_BIND_POOL_BIT */ : 0u;
    dslci.bindingCount = nb;
    dslci.pBindings = bindings;
    if (c->vkCreateDescriptorSetLayout(c->device, &dslci, NULL, &c->bindless_layout) == VX_VK_SUCCESS) {
        vx_VkDescriptorPoolSize psizes[5] = {
            { VX_VK_DESCRIPTOR_TYPE_STORAGE_BUF,   VX_VK_MAX_RES },
            { VX_VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE, VX_VK_MAX_RES },
            { VX_VK_DESCRIPTOR_TYPE_SAMPLER,       VX_VK_MAX_RES },
            { VX_VK_DESCRIPTOR_TYPE_STORAGE_IMAGE, VX_VK_MAX_RES },
            { VX_VK_DESCRIPTOR_TYPE_ACCEL_STRUCT,  VX_VK_MAX_RES }
        };
        vx_VkDescriptorPoolCreateInfo dpci = {0};
        dpci.sType = VX_VK_STRUCTURE_TYPE_DESC_POOL_INFO;
        dpci.flags = c->has_bindless ? 0x2u /* UPDATE_AFTER_BIND_BIT */ : 0u;
        dpci.maxSets = 1;
        dpci.poolSizeCount = nb;
        dpci.pPoolSizes = psizes;
        if (c->vkCreateDescriptorPool(c->device, &dpci, NULL, &c->bindless_pool) == VX_VK_SUCCESS) {
            vx_VkDescriptorSetAllocateInfo dsai = {
                VX_VK_STRUCTURE_TYPE_DESC_SET_ALLOC_INFO, NULL, c->bindless_pool, 1, &c->bindless_layout
            };
            c->vkAllocateDescriptorSets(c->device, &dsai, &c->bindless_set);
        }
    }

    vx_VkPushConstantRange pcr = { VX_VK_SHADER_STAGE_ALL, 0, 128 };
    vx_VkPipelineLayoutCreateInfo plci = {0};
    plci.sType = VX_VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_INFO;
    plci.setLayoutCount = c->bindless_layout ? 1u : 0u;
    plci.pSetLayouts = c->bindless_layout ? &c->bindless_layout : NULL;
    plci.pushConstantRangeCount = 1;
    plci.pPushConstantRanges = &pcr;
    c->vkCreatePipelineLayout(c->device, &plci, NULL, &c->global_layout);

    return c;
}

static inline vx_vk_ctx* vx_vk_create(uint32_t power_pref, int32_t adapter_idx, bool validation) {
    return vx_vk_open(power_pref, adapter_idx, validation, NULL);
}

/* Describes the physical devices in `adapter_index` order; the count is 0 without Vulkan. */
static inline void vx_vk_enumerate(vx_vk_adapter_list* out) {
    out->count = 0;
    (void)vx_vk_open(0, -1, false, out);
}

static inline const char* vx_vk_adapter_name(const vx_vk_adapter_list* list, uint32_t i) {
    return i < list->count ? list->adapters[i].name : "";
}

static inline const char* vx_vk_device_name(const vx_vk_ctx* c) { return c ? c->device_name : ""; }
static inline uint64_t vx_vk_poll(vx_vk_ctx* c);
static inline void vx_vk_wait_idle(vx_vk_ctx* c) {
    if (c && c->device) {
        c->vkDeviceWaitIdle(c->device);
        vx_vk_poll(c);
    }
}

static inline void vx_vk_destroy_surface(vx_vk_ctx* c);

static inline void vx_vk_destroy(vx_vk_ctx* c) {
    if (!c) return;
    vx_vk_destroy_surface(c);
    if (c->device) {
        c->vkDeviceWaitIdle(c->device);
        for (uint32_t i = 0; i < c->tlas_count; i++) {
            if (c->tlases[i].alive) {
                if (c->vkDestroyAccelerationStructureKHR && c->tlases[i].accel)
                    c->vkDestroyAccelerationStructureKHR(c->device, c->tlases[i].accel, NULL);
                if (c->tlases[i].storage_buf) { c->vkDestroyBuffer(c->device, c->tlases[i].storage_buf, NULL); c->vkFreeMemory(c->device, c->tlases[i].storage_mem, NULL); }
                if (c->tlases[i].scratch_buf) { c->vkDestroyBuffer(c->device, c->tlases[i].scratch_buf, NULL); c->vkFreeMemory(c->device, c->tlases[i].scratch_mem, NULL); }
                if (c->tlases[i].inst_buf)    { c->vkDestroyBuffer(c->device, c->tlases[i].inst_buf, NULL);    c->vkFreeMemory(c->device, c->tlases[i].inst_mem, NULL); }
            }
        }
        for (uint32_t i = 0; i < c->blas_count; i++) {
            if (c->blases[i].alive) {
                if (c->vkDestroyAccelerationStructureKHR && c->blases[i].accel)
                    c->vkDestroyAccelerationStructureKHR(c->device, c->blases[i].accel, NULL);
                if (c->blases[i].storage_buf) { c->vkDestroyBuffer(c->device, c->blases[i].storage_buf, NULL); c->vkFreeMemory(c->device, c->blases[i].storage_mem, NULL); }
                if (c->blases[i].scratch_buf) { c->vkDestroyBuffer(c->device, c->blases[i].scratch_buf, NULL); c->vkFreeMemory(c->device, c->blases[i].scratch_mem, NULL); }
            }
        }
        for (uint32_t i = 0; i < c->buf_count; i++) {
            if (c->buffers[i].alive) {
                c->vkDestroyBuffer(c->device, c->buffers[i].buf, NULL);
                c->vkFreeMemory(c->device, c->buffers[i].mem, NULL);
            }
        }
        for (uint32_t i = 0; i < c->tex_count; i++) {
            if (c->textures[i].alive) {
                if (c->textures[i].rt_view) c->vkDestroyImageView(c->device, c->textures[i].rt_view, NULL);
                if (c->textures[i].view) c->vkDestroyImageView(c->device, c->textures[i].view, NULL);
                c->vkDestroyImage(c->device, c->textures[i].img, NULL);
                c->vkFreeMemory(c->device, c->textures[i].mem, NULL);
            }
        }
        for (uint32_t i = 0; i < c->smp_count; i++) {
            if (c->samplers[i].alive) c->vkDestroySampler(c->device, c->samplers[i].smp, NULL);
        }
        for (uint32_t i = 0; i < c->pipe_count; i++) {
            if (c->pipes[i].alive) {
                c->vkDestroyPipeline(c->device, c->pipes[i].pipe, NULL);
                if (c->pipes[i].sbt_buf) {
                    c->vkDestroyBuffer(c->device, c->pipes[i].sbt_buf, NULL);
                    c->vkFreeMemory(c->device, c->pipes[i].sbt_mem, NULL);
                }
            }
        }
        if (c->global_layout) c->vkDestroyPipelineLayout(c->device, c->global_layout, NULL);
        if (c->bindless_pool) c->vkDestroyDescriptorPool(c->device, c->bindless_pool, NULL);
        if (c->bindless_layout) c->vkDestroyDescriptorSetLayout(c->device, c->bindless_layout, NULL);
        if (c->cmd_pool) c->vkDestroyCommandPool(c->device, c->cmd_pool, NULL);
        for (uint32_t i = 0; i < VX_VK_MAX_LISTS; i++) {
            if (c->lists[i].pool) c->vkDestroyCommandPool(c->device, c->lists[i].pool, NULL);
        }
        for (uint32_t i = 0; i < VX_VK_MAX_BATCHES; i++) {
            if (c->batches[i].fence) c->vkDestroyFence(c->device, c->batches[i].fence, NULL);
        }
        for (uint32_t i = 0; i < VX_VK_MAX_QUERY_SETS; i++) {
            if (c->query_sets[i].alive) c->vkDestroyQueryPool(c->device, c->query_sets[i].pool, NULL);
        }
        c->vkDestroyDevice(c->device, NULL);
    }
    if (c->instance) c->vkDestroyInstance(c->instance, NULL);
    /* Keep vulkan-1.dll / libvulkan loaded across hot-switches (Windows Vulkan loader/ICDs
     * do not reliably support FreeLibrary + re-LoadLibrary in the same process). */
    free(c);
}

/* ----- Buffers ----- */

static inline uint32_t vx_vk_create_buffer(vx_vk_ctx* c, size_t size_bytes) {
    if (!c || c->buf_count >= VX_VK_MAX_RES) return 0;
    size_t alloc_sz = size_bytes > 0 ? size_bytes : 16;
    vx_VkFlags usage = VX_VK_BUFFER_USAGE_TRANSFER_SRC | VX_VK_BUFFER_USAGE_TRANSFER_DST |
                       VX_VK_BUFFER_USAGE_STORAGE | VX_VK_BUFFER_USAGE_UNIFORM |
                       VX_VK_BUFFER_USAGE_VERTEX | VX_VK_BUFFER_USAGE_INDEX | VX_VK_BUFFER_USAGE_INDIRECT;
    if (c->has_accel_struct) usage |= VX_VK_BUFFER_USAGE_ACCEL_BUILD_IN;
    vx_VkBuffer buf = 0;
    vx_VkDeviceMemory mem = 0;
    vx_VkDeviceAddress addr = 0;
    if (!vx_vk_alloc_raw_buf(c, alloc_sz, usage,
            VX_VK_MEMORY_PROPERTY_HOST_VISIBLE | VX_VK_MEMORY_PROPERTY_HOST_COHERENT,
            c->has_bda, &buf, &mem, &addr)) {
        return 0;
    }
    uint32_t slot = c->buf_count++;
    c->buffers[slot].alive = true;
    c->buffers[slot].buf = buf;
    c->buffers[slot].mem = mem;
    c->buffers[slot].size = alloc_sz;
    c->buffers[slot].dev_addr = addr;

    if (c->bindless_set) {
        vx_VkDescriptorBufferInfo dbi = { buf, 0, (vx_VkDeviceSize)alloc_sz };
        vx_VkWriteDescriptorSet w = {0};
        w.sType = VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET;
        w.dstSet = c->bindless_set;
        w.dstBinding = 0;
        w.dstArrayElement = slot;
        w.descriptorCount = 1;
        w.descriptorType = VX_VK_DESCRIPTOR_TYPE_STORAGE_BUF;
        w.pBufferInfo = &dbi;
        c->vkUpdateDescriptorSets(c->device, 1, &w, 0, NULL);
    }
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_buffer(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        c->vkDeviceWaitIdle(c->device);
        c->vkDestroyBuffer(c->device, c->buffers[slot].buf, NULL);
        c->vkFreeMemory(c->device, c->buffers[slot].mem, NULL);
        c->buffers[slot].alive = false;
    }
}

static inline bool vx_vk_write_buffer(vx_vk_ctx* c, uint32_t handle, size_t offset, const void* data, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    void* mapped = NULL;
    if (c->vkMapMemory(c->device, c->buffers[slot].mem, (vx_VkDeviceSize)offset, (vx_VkDeviceSize)len, 0, &mapped) != VX_VK_SUCCESS) return false;
    memcpy(mapped, data, len);
    c->vkUnmapMemory(c->device, c->buffers[slot].mem);
    return true;
}

static inline bool vx_vk_read_buffer(vx_vk_ctx* c, uint32_t handle, size_t offset, void* dst, size_t len) {
    if (!c || handle == 0) return false;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return false;
    if (len == 0) return true;
    void* mapped = NULL;
    if (c->vkMapMemory(c->device, c->buffers[slot].mem, (vx_VkDeviceSize)offset, (vx_VkDeviceSize)len, 0, &mapped) != VX_VK_SUCCESS) return false;
    memcpy(dst, mapped, len);
    c->vkUnmapMemory(c->device, c->buffers[slot].mem);
    return true;
}

/* ----- Textures & Samplers ----- */

static inline uint32_t vx_vk_mip_dim(uint32_t base, uint32_t mip) {
    uint32_t e = mip < 32 ? (base >> mip) : 0u;
    return e > 0 ? e : 1u;
}

static inline vx_vk_tex_slot* vx_vk_tex(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0 || (handle & 0xFF000000u) == VX_VK_SWAPCHAIN_TEX_BASE) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tex_count || !c->textures[slot].alive) return NULL;
    return &c->textures[slot];
}

static inline vx_vk_buf_slot* vx_vk_buf(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= c->buf_count || !c->buffers[slot].alive) return NULL;
    return &c->buffers[slot];
}

/* Bytes of one tightly packed mip level of one layer (all depth slices for 3D). */
static inline size_t vx_vk_mip_bytes(const vx_vk_tex_slot* t, uint32_t mip) {
    size_t bw = (vx_vk_mip_dim(t->width, mip) + t->block - 1) / t->block;
    size_t bh = (vx_vk_mip_dim(t->height, mip) + t->block - 1) / t->block;
    return bw * bh * (size_t)vx_vk_mip_dim(t->depth, mip) * t->bpp;
}

/* True when the device can use `fmt_enum` as a texture with `usage_flags` (TEX_* bits): sampled,
 * plus color / depth attachment and storage when requested. */
static inline bool vx_vk_format_supported(vx_vk_ctx* c, uint32_t fmt_enum, uint32_t usage_flags) {
    if (!c || fmt_enum >= VX_VK_FMT_COUNT) return false;
    vx_VkFormatProperties fp = {0};
    c->vkGetPhysicalDeviceFormatProperties(c->phys, vx_vk_fmt_from_enum(fmt_enum), &fp);
    vx_VkFlags need = 0x1u; /* SAMPLED_IMAGE */
    bool depth = vx_vk_fmt_is_depth(fmt_enum);
    if (vx_vk_block_from_enum(fmt_enum) == 1) {
        if (depth || (usage_flags & (1u << 3))) need |= 0x200u;   /* DEPTH_STENCIL_ATTACHMENT */
        else need |= 0x80u;                                       /* COLOR_ATTACHMENT */
        if ((usage_flags & (1u << 1)) && !depth) need |= 0x2u;    /* STORAGE_IMAGE */
    }
    return (fp.optimalTilingFeatures & need) == need;
}

/* dim: 0 = 2D, 1 = 3D, 2 = Cube, 3 = 2D array. Returns 0 on failure. */
static inline uint32_t vx_vk_create_texture(vx_vk_ctx* c, uint32_t w, uint32_t h, uint32_t depth_or_layers,
                                            uint32_t mips, uint32_t dim, uint32_t fmt_enum, uint32_t usage_flags,
                                            uint32_t samples) {
    if (!c || c->tex_count >= VX_VK_MAX_RES || fmt_enum >= VX_VK_FMT_COUNT) return 0;
    uint32_t tw = w > 0 ? w : 1;
    uint32_t th = h > 0 ? h : 1;
    uint32_t n = depth_or_layers > 0 ? depth_or_layers : 1;
    uint32_t td = dim == 1 ? n : 1;
    uint32_t tl = dim == 1 ? 1 : n;
    if (dim == 2 && tl < 6) tl = 6;
    uint32_t tm = mips > 0 ? mips : 1;
    uint32_t ts = samples > 0 ? samples : 1;
    if (ts != 1 && ts != 2 && ts != 4 && ts != 8) return 0;
    if (ts > c->max_samples || (ts > 1 && (tm > 1 || dim != 0))) return 0;
    if ((vx_vk_fmt_is_bc(fmt_enum) && !c->has_bc) || (vx_vk_fmt_is_astc(fmt_enum) && !c->has_astc)) return 0;
    uint32_t vk_fmt = vx_vk_fmt_from_enum(fmt_enum);
    bool is_depth = vx_vk_fmt_is_depth(fmt_enum);
    bool compressed = vx_vk_block_from_enum(fmt_enum) > 1;
    uint32_t aspect = vx_vk_aspect_from_enum(fmt_enum);

    vx_VkFlags vk_usage = VX_VK_IMAGE_USAGE_TRANSFER_SRC | VX_VK_IMAGE_USAGE_TRANSFER_DST | VX_VK_IMAGE_USAGE_SAMPLED;
    if (!compressed) {
        if (is_depth || (usage_flags & (1u << 3))) vk_usage |= VX_VK_IMAGE_USAGE_DEPTH_ATTACH;
        else vk_usage |= VX_VK_IMAGE_USAGE_COLOR_ATTACH;
        if ((usage_flags & (1u << 1)) && !is_depth && ts == 1) vk_usage |= VX_VK_IMAGE_USAGE_STORAGE;
    }

    vx_VkImageCreateInfo ici = {0};
    ici.sType = VX_VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    ici.flags = dim == 2 ? 0x10u /* CUBE_COMPATIBLE */ : 0u;
    ici.imageType = dim == 1 ? 2u /* 3D */ : 1u /* 2D */;
    ici.format = vk_fmt;
    ici.extent.width = tw;
    ici.extent.height = th;
    ici.extent.depth = td;
    ici.mipLevels = tm;
    ici.arrayLayers = tl;
    ici.samples = ts;
    ici.tiling = 0; /* OPTIMAL */
    ici.usage = vk_usage;
    ici.sharingMode = 0;
    ici.initialLayout = VX_VK_IMAGE_LAYOUT_UNDEFINED;

    vx_VkImage img = 0;
    if (c->vkCreateImage(c->device, &ici, NULL, &img) != VX_VK_SUCCESS) return 0;
    vx_VkMemoryRequirements req;
    c->vkGetImageMemoryRequirements(c->device, img, &req);
    vx_VkMemoryAllocateInfo mai = {0};
    mai.sType = VX_VK_STRUCTURE_TYPE_MEMORY_ALLOC_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = vx_vk_find_mem_type(c, req.memoryTypeBits, VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL);
    vx_VkDeviceMemory mem = 0;
    if (c->vkAllocateMemory(c->device, &mai, NULL, &mem) != VX_VK_SUCCESS) {
        c->vkDestroyImage(c->device, img, NULL);
        return 0;
    }
    c->vkBindImageMemory(c->device, img, mem, 0);

    /* Sampling view: every mip and layer, depth aspect only for depth/stencil formats. */
    static const uint32_t view_types[4] = { 1u /* 2D */, 2u /* 3D */, 3u /* CUBE */, 5u /* 2D_ARRAY */ };
    vx_VkImageViewCreateInfo ivci = {0};
    ivci.sType = VX_VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    ivci.image = img;
    ivci.viewType = view_types[dim < 4 ? dim : 0];
    ivci.format = vk_fmt;
    ivci.subresourceRange.aspectMask = is_depth ? 2u : 1u;
    ivci.subresourceRange.levelCount = tm;
    ivci.subresourceRange.layerCount = tl;
    vx_VkImageView view = 0;
    if (c->vkCreateImageView(c->device, &ivci, NULL, &view) != VX_VK_SUCCESS) {
        c->vkDestroyImage(c->device, img, NULL);
        c->vkFreeMemory(c->device, mem, NULL);
        return 0;
    }
    /* Attachment view: mip 0 / layer 0 with every aspect. */
    vx_VkImageView rt_view = 0;
    if (!compressed && dim != 1) {
        ivci.viewType = 1u;
        ivci.subresourceRange.aspectMask = aspect;
        ivci.subresourceRange.levelCount = 1;
        ivci.subresourceRange.layerCount = 1;
        if (c->vkCreateImageView(c->device, &ivci, NULL, &rt_view) != VX_VK_SUCCESS) rt_view = 0;
    }

    uint32_t slot = c->tex_count++;
    vx_vk_tex_slot* t = &c->textures[slot];
    memset(t, 0, sizeof(*t));
    t->alive = true;
    t->img = img;
    t->mem = mem;
    t->view = view;
    t->rt_view = rt_view;
    t->width = tw;
    t->height = th;
    t->depth = td;
    t->layers = tl;
    t->mips = tm;
    t->samples = ts;
    t->fmt_enum = fmt_enum;
    t->vk_format = vk_fmt;
    t->bpp = vx_vk_bpp_from_enum(fmt_enum);
    t->block = vx_vk_block_from_enum(fmt_enum);
    t->aspect = aspect;
    t->layout = VX_VK_IMAGE_LAYOUT_UNDEFINED;

    bool storage = (vk_usage & VX_VK_IMAGE_USAGE_STORAGE) != 0;
    t->rest = storage ? VX_VK_IMAGE_LAYOUT_GENERAL : VX_VK_IMAGE_LAYOUT_SHADER_READ;
    if (storage) {
        /* A shader may write a storage image before anything else touches it. */
        vx_vk_one_shot_begin(c);
        vx_vk_transition_image(c, c->xfer_cmd, t->img, t->aspect, VX_VK_IMAGE_LAYOUT_UNDEFINED, t->rest);
        vx_vk_one_shot_end(c);
        t->layout = t->rest;
    }

    /* Bindless slots: 2D and cube single-sample textures are sampled through binding 1; 2D storage
     * textures are also bound as storage images through binding 4. */
    if (c->bindless_set && (dim == 0 || dim == 2) && ts == 1) {
        vx_VkDescriptorImageInfo dii = { 0, view, t->rest };
        vx_VkWriteDescriptorSet wd = {0};
        wd.sType = VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET;
        wd.dstSet = c->bindless_set;
        wd.dstBinding = 1;
        wd.dstArrayElement = slot;
        wd.descriptorCount = 1;
        wd.descriptorType = VX_VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE;
        wd.pImageInfo = &dii;
        c->vkUpdateDescriptorSets(c->device, 1, &wd, 0, NULL);
        if (storage && dim == 0 && rt_view) {
            vx_VkDescriptorImageInfo sii = { 0, rt_view, VX_VK_IMAGE_LAYOUT_GENERAL };
            wd.dstBinding = 4;
            wd.descriptorType = VX_VK_DESCRIPTOR_TYPE_STORAGE_IMAGE;
            wd.pImageInfo = &sii;
            c->vkUpdateDescriptorSets(c->device, 1, &wd, 0, NULL);
        }
    }
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_texture(vx_vk_ctx* c, uint32_t handle) {
    vx_vk_tex_slot* t = vx_vk_tex(c, handle);
    if (!t) return;
    c->vkDeviceWaitIdle(c->device);
    if (t->rt_view) c->vkDestroyImageView(c->device, t->rt_view, NULL);
    if (t->view) c->vkDestroyImageView(c->device, t->view, NULL);
    c->vkDestroyImage(c->device, t->img, NULL);
    c->vkFreeMemory(c->device, t->mem, NULL);
    t->alive = false;
}

static inline void vx_vk_fill_copy_region(const vx_vk_tex_slot* t, uint32_t mip, uint32_t layer, vx_VkBufferImageCopy* region) {
    memset(region, 0, sizeof(*region));
    /* Buffer <-> image copies of depth/stencil formats move the depth aspect. */
    region->imageSubresource.aspectMask = (t->aspect & 2u) ? 2u : t->aspect;
    region->imageSubresource.mipLevel = mip;
    region->imageSubresource.baseArrayLayer = layer;
    region->imageSubresource.layerCount = 1;
    region->imageExtent.width = vx_vk_mip_dim(t->width, mip);
    region->imageExtent.height = vx_vk_mip_dim(t->height, mip);
    region->imageExtent.depth = vx_vk_mip_dim(t->depth, mip);
}

static inline bool vx_vk_write_texture(vx_vk_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, const void* data, size_t len) {
    vx_vk_tex_slot* t = vx_vk_tex(c, handle);
    if (!t || !data || len == 0 || mip >= t->mips || layer >= t->layers || t->samples > 1) return false;
    size_t need = vx_vk_mip_bytes(t, mip);
    if (len < need) return false;
    vx_VkBuffer stg_buf = 0;
    vx_VkDeviceMemory stg_mem = 0;
    if (!vx_vk_alloc_raw_buf(c, need, VX_VK_BUFFER_USAGE_TRANSFER_SRC,
            VX_VK_MEMORY_PROPERTY_HOST_VISIBLE | VX_VK_MEMORY_PROPERTY_HOST_COHERENT,
            false, &stg_buf, &stg_mem, NULL)) return false;
    void* mapped = NULL;
    c->vkMapMemory(c->device, stg_mem, 0, (vx_VkDeviceSize)need, 0, &mapped);
    memcpy(mapped, data, need);
    c->vkUnmapMemory(c->device, stg_mem);

    vx_vk_one_shot_begin(c);
    vx_vk_transition_image(c, c->xfer_cmd, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_DST);
    vx_VkBufferImageCopy region;
    vx_vk_fill_copy_region(t, mip, layer, &region);
    c->vkCmdCopyBufferToImage(c->xfer_cmd, stg_buf, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, 1, &region);
    vx_vk_transition_image(c, c->xfer_cmd, t->img, t->aspect, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, t->rest);
    vx_vk_one_shot_end(c);
    t->layout = t->rest;

    c->vkDestroyBuffer(c->device, stg_buf, NULL);
    c->vkFreeMemory(c->device, stg_mem, NULL);
    return true;
}

static inline bool vx_vk_read_texture(vx_vk_ctx* c, uint32_t handle, uint32_t mip, uint32_t layer, void* dst, size_t len) {
    vx_vk_tex_slot* t = vx_vk_tex(c, handle);
    if (!t || !dst || len == 0 || mip >= t->mips || layer >= t->layers || t->samples > 1) return false;
    size_t img_bytes = vx_vk_mip_bytes(t, mip);
    size_t copy_bytes = len < img_bytes ? len : img_bytes;

    vx_VkBuffer stg_buf = 0;
    vx_VkDeviceMemory stg_mem = 0;
    if (!vx_vk_alloc_raw_buf(c, img_bytes, VX_VK_BUFFER_USAGE_TRANSFER_DST,
            VX_VK_MEMORY_PROPERTY_HOST_VISIBLE | VX_VK_MEMORY_PROPERTY_HOST_COHERENT,
            false, &stg_buf, &stg_mem, NULL)) return false;

    vx_vk_one_shot_begin(c);
    vx_vk_transition_image(c, c->xfer_cmd, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC);
    vx_VkBufferImageCopy region;
    vx_vk_fill_copy_region(t, mip, layer, &region);
    c->vkCmdCopyImageToBuffer(c->xfer_cmd, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, stg_buf, 1, &region);
    vx_vk_transition_image(c, c->xfer_cmd, t->img, t->aspect, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, t->rest);
    vx_vk_one_shot_end(c);
    t->layout = t->rest;

    void* mapped = NULL;
    c->vkMapMemory(c->device, stg_mem, 0, (vx_VkDeviceSize)copy_bytes, 0, &mapped);
    memcpy(dst, mapped, copy_bytes);
    c->vkUnmapMemory(c->device, stg_mem);

    c->vkDestroyBuffer(c->device, stg_buf, NULL);
    c->vkFreeMemory(c->device, stg_mem, NULL);
    return true;
}

static inline uint32_t vx_vk_create_sampler(vx_vk_ctx* c, uint32_t mag, uint32_t min, uint32_t wrap_u, uint32_t wrap_v) {
    if (!c || c->smp_count >= VX_VK_MAX_RES) return 0;
    vx_VkSamplerCreateInfo sci = {0};
    sci.sType = VX_VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    sci.magFilter = mag == 0 ? 1u : 0u;
    sci.minFilter = min == 0 ? 1u : 0u;
    sci.addressModeU = wrap_u == 1 ? 2u : (wrap_u == 2 ? 1u : 0u);
    sci.addressModeV = wrap_v == 1 ? 2u : (wrap_v == 2 ? 1u : 0u);
    sci.addressModeW = sci.addressModeU;
    sci.maxLod = 16.0f;
    vx_VkSampler smp = 0;
    if (c->vkCreateSampler(c->device, &sci, NULL, &smp) != VX_VK_SUCCESS) return 0;
    uint32_t slot = c->smp_count++;
    c->samplers[slot].alive = true;
    c->samplers[slot].smp = smp;

    if (c->bindless_set) {
        vx_VkDescriptorImageInfo dii = { smp, 0, 0 };
        vx_VkWriteDescriptorSet wd = {0};
        wd.sType = VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET;
        wd.dstSet = c->bindless_set;
        wd.dstBinding = 2;
        wd.dstArrayElement = slot;
        wd.descriptorCount = 1;
        wd.descriptorType = VX_VK_DESCRIPTOR_TYPE_SAMPLER;
        wd.pImageInfo = &dii;
        c->vkUpdateDescriptorSets(c->device, 1, &wd, 0, NULL);
    }
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_sampler(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->smp_count && c->samplers[slot].alive) {
        c->vkDeviceWaitIdle(c->device);
        c->vkDestroySampler(c->device, c->samplers[slot].smp, NULL);
        c->samplers[slot].alive = false;
    }
}

/* ----- Pipelines ----- */

static inline uint32_t vx_vk_create_compute_pipeline(vx_vk_ctx* c, const uint32_t* spv, size_t spv_len) {
    if (!c || !spv || spv_len == 0 || c->pipe_count >= VX_VK_MAX_RES) return 0;
    vx_VkShaderModuleCreateInfo smci = { VX_VK_STRUCTURE_TYPE_SHADER_MODULE_INFO, NULL, 0, spv_len * 4, spv };
    vx_VkShaderModule mod = 0;
    if (c->vkCreateShaderModule(c->device, &smci, NULL, &mod) != VX_VK_SUCCESS) return 0;

    vx_VkComputePipelineCreateInfo cpci = {0};
    cpci.sType = VX_VK_STRUCTURE_TYPE_COMPUTE_PIPE_INFO;
    cpci.stage.sType = VX_VK_STRUCTURE_TYPE_SHADER_STAGE_INFO;
    cpci.stage.stage = VX_VK_SHADER_STAGE_COMPUTE_BIT;
    cpci.stage.module = mod;
    cpci.stage.pName = "main";
    cpci.layout = c->global_layout;

    vx_VkPipeline pipe = 0;
    vx_VkResult r = c->vkCreateComputePipelines(c->device, 0, 1, &cpci, NULL, &pipe);
    c->vkDestroyShaderModule(c->device, mod, NULL);
    if (r != VX_VK_SUCCESS) return 0;

    uint32_t slot = c->pipe_count++;
    c->pipes[slot].alive = true;
    c->pipes[slot].pipe = pipe;
    c->pipes[slot].kind = 1;
    return vx_vk_pack(slot + 1, 1);
}

/* Pipeline state beyond the original argument list: MSAA and stencil. Ops/compare use the Vex
 * enum order (`StencilOp` matches VkStencilOp; `CompareOp` goes through vx_vk_cmp_from_enum). */
typedef struct vx_vk_raster_ext {
    uint32_t samples;
    bool stencil;
    uint32_t front_fail, front_depth_fail, front_pass, front_cmp;
    uint32_t back_fail, back_depth_fail, back_pass, back_cmp;
    uint32_t read_mask, write_mask;
} vx_vk_raster_ext;

static inline uint32_t vx_vk_cmp_from_enum(uint32_t cmp) {
    switch (cmp) {
        case 0: return 1u; /* Less */
        case 1: return 3u; /* LessOrEqual */
        case 2: return 2u; /* Equal */
        case 3: return 4u; /* Greater */
        case 4: return 6u; /* GreaterOrEqual */
        case 5: return 5u; /* NotEqual */
        case 6: return 7u; /* Always */
        case 7: return 0u; /* Never */
        default: return 1u;
    }
}

static inline uint32_t vx_vk_create_raster_pipeline(
    vx_vk_ctx* c,
    const uint32_t* vs_spv, size_t vs_len,
    const uint32_t* fs_spv, size_t fs_len,
    const vx_gpu_shader_desc* vs_desc,
    uint32_t topology,
    uint32_t cull_mode,
    uint32_t front_face,
    bool wireframe,
    uint32_t blend_mode,
    bool depth_test,
    bool depth_write,
    uint32_t depth_cmp,
    uint32_t color_fmt_enum,
    bool has_depth_fmt,
    uint32_t depth_fmt_enum,
    const vx_vk_raster_ext* ext
) {
    if (!c || !vs_spv || vs_len == 0 || !fs_spv || fs_len == 0 || c->pipe_count >= VX_VK_MAX_RES) return 0;
    vx_VkShaderModuleCreateInfo vci = { VX_VK_STRUCTURE_TYPE_SHADER_MODULE_INFO, NULL, 0, vs_len * 4, vs_spv };
    vx_VkShaderModuleCreateInfo fci = { VX_VK_STRUCTURE_TYPE_SHADER_MODULE_INFO, NULL, 0, fs_len * 4, fs_spv };
    vx_VkShaderModule vmod = 0, fmod = 0;
    if (c->vkCreateShaderModule(c->device, &vci, NULL, &vmod) != VX_VK_SUCCESS) return 0;
    if (c->vkCreateShaderModule(c->device, &fci, NULL, &fmod) != VX_VK_SUCCESS) {
        c->vkDestroyShaderModule(c->device, vmod, NULL);
        return 0;
    }

    vx_VkPipelineShaderStageCreateInfo stages[2] = {
        { VX_VK_STRUCTURE_TYPE_SHADER_STAGE_INFO, NULL, 0, VX_VK_SHADER_STAGE_VERTEX_BIT, vmod, "main", NULL },
        { VX_VK_STRUCTURE_TYPE_SHADER_STAGE_INFO, NULL, 0, VX_VK_SHADER_STAGE_FRAGMENT_BIT, fmod, "main", NULL }
    };

    vx_VkVertexInputBindingDescription vbind = { 0, vs_desc ? vs_desc->vertex_stride : 0, 0 };
    vx_VkVertexInputAttributeDescription vattrs[16];
    uint32_t vattr_n = 0;
    if (vs_desc && vs_desc->vertex_attrs) {
        size_t n = vs_desc->vertex_attr_count < 16 ? vs_desc->vertex_attr_count : 16;
        for (size_t i = 0; i < n; i++) {
            const vx_gpu_vertex_attr* a = &vs_desc->vertex_attrs[i];
            uint32_t fmt = VX_VK_FORMAT_R32G32B32_SFLOAT;
            if (a->format == 0) {
                if (a->components == 1) fmt = VX_VK_FORMAT_R32_SFLOAT;
                else if (a->components == 2) fmt = VX_VK_FORMAT_R32G32_SFLOAT;
                else if (a->components == 3) fmt = VX_VK_FORMAT_R32G32B32_SFLOAT;
                else fmt = VX_VK_FORMAT_R32G32B32A32_SFLOAT;
            } else if (a->format == 1) fmt = VX_VK_FORMAT_R32_SINT;
            else fmt = VX_VK_FORMAT_R32_UINT;
            vattrs[vattr_n].location = a->location;
            vattrs[vattr_n].binding = 0;
            vattrs[vattr_n].format = fmt;
            vattrs[vattr_n].offset = a->offset;
            vattr_n++;
        }
    }
    vx_VkPipelineVertexInputStateCreateInfo vi = {
        VX_VK_STRUCTURE_TYPE_VERTEX_INPUT_INFO, NULL, 0,
        vattr_n > 0 ? 1u : 0u, vattr_n > 0 ? &vbind : NULL,
        vattr_n, vattr_n > 0 ? vattrs : NULL
    };

    uint32_t vk_topo = 3u; /* TRIANGLE_LIST */
    if (topology == 1) vk_topo = 4u;
    else if (topology == 2) vk_topo = 1u;
    else if (topology == 3) vk_topo = 2u;
    else if (topology == 4) vk_topo = 0u;
    vx_VkPipelineInputAssemblyStateCreateInfo ia = { VX_VK_STRUCTURE_TYPE_INPUT_ASSEMBLY_INFO, NULL, 0, vk_topo, 0 };
    vx_VkPipelineViewportStateCreateInfo vp = { VX_VK_STRUCTURE_TYPE_VIEWPORT_STATE_INFO, NULL, 0, 1, NULL, 1, NULL };

    uint32_t vk_cull = (cull_mode == 1) ? 2u /* BACK */ : (cull_mode == 2) ? 1u /* FRONT */ : 0u;
    uint32_t vk_ff = (front_face == 1) ? 1u /* CW */ : 0u /* CCW */;
    vx_VkPipelineRasterizationStateCreateInfo rs = {
        VX_VK_STRUCTURE_TYPE_RASTER_STATE_INFO, NULL, 0, 0, 0,
        wireframe ? 1u /* LINE */ : 0u /* FILL */, vk_cull, vk_ff, 0, 0.0f, 0.0f, 0.0f, 1.0f
    };
    uint32_t samples = (ext && ext->samples > 0) ? ext->samples : 1u;
    vx_VkPipelineMultisampleStateCreateInfo ms = { VX_VK_STRUCTURE_TYPE_MULTISAMPLE_INFO, NULL, 0, samples, 0, 0.0f, NULL, 0, 0 };

    vx_VkPipelineDepthStencilStateCreateInfo dss = {0};
    dss.sType = VX_VK_STRUCTURE_TYPE_DEPTH_STENCIL_INFO;
    dss.depthTestEnable = depth_test ? 1u : 0u;
    dss.depthWriteEnable = depth_write ? 1u : 0u;
    dss.depthCompareOp = vx_vk_cmp_from_enum(depth_cmp);
    bool stencil_on = ext && ext->stencil && has_depth_fmt && vx_vk_fmt_has_stencil(depth_fmt_enum);
    if (stencil_on) {
        uint32_t rm = ext->read_mask ? ext->read_mask : 0xFFu;
        uint32_t wm = ext->write_mask ? ext->write_mask : 0xFFu;
        dss.stencilTestEnable = 1u;
        dss.front = (vx_VkStencilOpState){ ext->front_fail, ext->front_pass, ext->front_depth_fail,
                                           vx_vk_cmp_from_enum(ext->front_cmp), rm, wm, 0 };
        dss.back = (vx_VkStencilOpState){ ext->back_fail, ext->back_pass, ext->back_depth_fail,
                                          vx_vk_cmp_from_enum(ext->back_cmp), rm, wm, 0 };
    }

    vx_VkPipelineColorBlendAttachmentState cba = { 0, 0, 0, 0, 0, 0, 0, 0xFu };
    if (blend_mode == 1) { /* AlphaBlend */
        cba.blendEnable = 1;
        cba.srcColorBlendFactor = 6u; /* SRC_ALPHA */
        cba.dstColorBlendFactor = 7u; /* ONE_MINUS_SRC_ALPHA */
        cba.srcAlphaBlendFactor = 1u; /* ONE */
        cba.dstAlphaBlendFactor = 7u;
    } else if (blend_mode == 2) { /* Additive */
        cba.blendEnable = 1;
        cba.srcColorBlendFactor = 1u;
        cba.dstColorBlendFactor = 1u;
        cba.srcAlphaBlendFactor = 1u;
        cba.dstAlphaBlendFactor = 1u;
    } else if (blend_mode == 3) { /* PremultipliedAlpha */
        cba.blendEnable = 1;
        cba.srcColorBlendFactor = 1u;
        cba.dstColorBlendFactor = 7u;
        cba.srcAlphaBlendFactor = 1u;
        cba.dstAlphaBlendFactor = 7u;
    }
    vx_VkPipelineColorBlendStateCreateInfo cb = { VX_VK_STRUCTURE_TYPE_COLOR_BLEND_INFO, NULL, 0, 0, 0, 1, &cba, {0,0,0,0} };
    uint32_t dyn_states[3] = { 0u /* VIEWPORT */, 1u /* SCISSOR */, 8u /* STENCIL_REFERENCE */ };
    vx_VkPipelineDynamicStateCreateInfo ds = { VX_VK_STRUCTURE_TYPE_DYNAMIC_STATE_INFO, NULL, 0, stencil_on ? 3u : 2u, dyn_states };

    uint32_t color_fmt = (color_fmt_enum == 0xFFFFFFFFu)
        ? (c->swap_format ? c->swap_format : VX_VK_FORMAT_B8G8R8A8_UNORM)
        : vx_vk_fmt_from_enum(color_fmt_enum);
    uint32_t depth_fmt = has_depth_fmt ? vx_vk_fmt_from_enum(depth_fmt_enum) : 0u;
    uint32_t stencil_fmt = (has_depth_fmt && vx_vk_fmt_has_stencil(depth_fmt_enum)) ? depth_fmt : 0u;
    vx_VkPipelineRenderingCreateInfo pr = { VX_VK_STRUCTURE_TYPE_PIPE_RENDERING_INFO, NULL, 0, 1, &color_fmt, depth_fmt, stencil_fmt };

    vx_VkGraphicsPipelineCreateInfo gpci = {0};
    gpci.sType = VX_VK_STRUCTURE_TYPE_GRAPHICS_PIPE_INFO;
    gpci.pNext = &pr;
    gpci.stageCount = 2;
    gpci.pStages = stages;
    gpci.pVertexInputState = &vi;
    gpci.pInputAssemblyState = &ia;
    gpci.pViewportState = &vp;
    gpci.pRasterizationState = &rs;
    gpci.pMultisampleState = &ms;
    gpci.pDepthStencilState = &dss;
    gpci.pColorBlendState = &cb;
    gpci.pDynamicState = &ds;
    gpci.layout = c->global_layout;

    vx_VkPipeline pipe = 0;
    vx_VkResult r = c->vkCreateGraphicsPipelines(c->device, 0, 1, &gpci, NULL, &pipe);
    c->vkDestroyShaderModule(c->device, vmod, NULL);
    c->vkDestroyShaderModule(c->device, fmod, NULL);
    if (r != VX_VK_SUCCESS) return 0;

    uint32_t slot = c->pipe_count++;
    c->pipes[slot].alive = true;
    c->pipes[slot].pipe = pipe;
    c->pipes[slot].kind = 0;
    return vx_vk_pack(slot + 1, 1);
}

#define VX_VK_RT_MAX_MISS 16u
#define VX_VK_RT_MAX_HIT_GROUPS 16u
#define VX_VK_RT_MAX_STAGES (1u + VX_VK_RT_MAX_MISS + 2u * VX_VK_RT_MAX_HIT_GROUPS)
#define VX_VK_RT_MAX_GROUPS (1u + VX_VK_RT_MAX_MISS + VX_VK_RT_MAX_HIT_GROUPS)
#define VX_VK_RT_NO_SHADER 0xFFFFFFFFu /* VK_SHADER_UNUSED_KHR */

/* SPIR-V of one ray tracing shader; `len` is in words, 0 = absent. */
typedef struct vx_vk_rt_shader {
    const uint32_t* words;
    size_t len;
} vx_vk_rt_shader;

typedef struct vx_vk_rt_hit_group {
    vx_vk_rt_shader closest_hit;
    vx_vk_rt_shader any_hit;
} vx_vk_rt_hit_group;

typedef struct vx_vk_rt_build {
    vx_VkShaderModule modules[VX_VK_RT_MAX_STAGES];
    vx_VkPipelineShaderStageCreateInfo stages[VX_VK_RT_MAX_STAGES];
    uint32_t stage_count;
} vx_vk_rt_build;

/* Adds one stage and returns its index, VX_VK_RT_NO_SHADER on failure. */
static inline uint32_t vx_vk_rt_add_stage(vx_vk_ctx* c, vx_vk_rt_build* b, vx_vk_rt_shader sh, uint32_t stage_bit) {
    vx_VkShaderModuleCreateInfo ci = { VX_VK_STRUCTURE_TYPE_SHADER_MODULE_INFO, NULL, 0, sh.len * 4, sh.words };
    vx_VkShaderModule mod = 0;
    if (c->vkCreateShaderModule(c->device, &ci, NULL, &mod) != VX_VK_SUCCESS) return VX_VK_RT_NO_SHADER;
    uint32_t i = b->stage_count++;
    b->modules[i] = mod;
    b->stages[i] = (vx_VkPipelineShaderStageCreateInfo){ VX_VK_STRUCTURE_TYPE_SHADER_STAGE_INFO, NULL, 0, stage_bit, mod, "main", NULL };
    return i;
}

static inline uint32_t vx_vk_align_u32(uint32_t v, uint32_t a) { return (v + a - 1u) / a * a; }

/* Group order is ray generation, every miss shader, then every hit group; the shader binding table
 * has the same order, so `miss_index` and `sbt_offset` in `trace_ray` index these arrays. */
static inline uint32_t vx_vk_create_rt_pipeline(
    vx_vk_ctx* c,
    vx_vk_rt_shader ray_gen,
    const vx_vk_rt_shader* misses, uint32_t miss_count,
    const vx_vk_rt_hit_group* hits, uint32_t hit_count,
    uint32_t max_rec
) {
    if (!c || !c->has_rt_pipeline || !c->vkCreateRayTracingPipelinesKHR || !c->vkGetRayTracingShaderGroupHandlesKHR) return 0;
    if (!ray_gen.words || ray_gen.len == 0 || c->pipe_count >= VX_VK_MAX_RES) return 0;
    if (miss_count > VX_VK_RT_MAX_MISS || hit_count > VX_VK_RT_MAX_HIT_GROUPS) return 0;

    vx_vk_rt_build b = {0};
    vx_VkRayTracingShaderGroupCreateInfoKHR groups[VX_VK_RT_MAX_GROUPS];
    uint32_t group_n = 0;
    bool ok = true;

    uint32_t rg = vx_vk_rt_add_stage(c, &b, ray_gen, VX_VK_SHADER_STAGE_RAYGEN_BIT);
    ok = rg != VX_VK_RT_NO_SHADER;
    groups[group_n++] = (vx_VkRayTracingShaderGroupCreateInfoKHR){ VX_VK_STRUCTURE_TYPE_RT_SHADER_GROUP_INFO, NULL, 0u /* GENERAL */, rg, VX_VK_RT_NO_SHADER, VX_VK_RT_NO_SHADER, VX_VK_RT_NO_SHADER, NULL };
    for (uint32_t i = 0; ok && i < miss_count; i++) {
        uint32_t st = vx_vk_rt_add_stage(c, &b, misses[i], VX_VK_SHADER_STAGE_MISS_BIT);
        ok = st != VX_VK_RT_NO_SHADER;
        groups[group_n++] = (vx_VkRayTracingShaderGroupCreateInfoKHR){ VX_VK_STRUCTURE_TYPE_RT_SHADER_GROUP_INFO, NULL, 0u, st, VX_VK_RT_NO_SHADER, VX_VK_RT_NO_SHADER, VX_VK_RT_NO_SHADER, NULL };
    }
    for (uint32_t i = 0; ok && i < hit_count; i++) {
        uint32_t closest = VX_VK_RT_NO_SHADER, any = VX_VK_RT_NO_SHADER;
        if (hits[i].closest_hit.len > 0) {
            closest = vx_vk_rt_add_stage(c, &b, hits[i].closest_hit, VX_VK_SHADER_STAGE_CLOSEST_HIT_BIT);
            ok = closest != VX_VK_RT_NO_SHADER;
        }
        if (ok && hits[i].any_hit.len > 0) {
            any = vx_vk_rt_add_stage(c, &b, hits[i].any_hit, VX_VK_SHADER_STAGE_ANY_HIT_BIT);
            ok = any != VX_VK_RT_NO_SHADER;
        }
        groups[group_n++] = (vx_VkRayTracingShaderGroupCreateInfoKHR){ VX_VK_STRUCTURE_TYPE_RT_SHADER_GROUP_INFO, NULL, 1u /* TRIANGLES_HIT_GROUP */, VX_VK_RT_NO_SHADER, closest, any, VX_VK_RT_NO_SHADER, NULL };
    }

    vx_VkPipeline pipe = 0;
    if (ok) {
        uint32_t depth = max_rec > 0 ? max_rec : 1u;
        if (c->rt_max_recursion && depth > c->rt_max_recursion) depth = c->rt_max_recursion;
        vx_VkRayTracingPipelineCreateInfoKHR rtci = {0};
        rtci.sType = VX_VK_STRUCTURE_TYPE_RT_PIPE_CREATE_INFO;
        rtci.stageCount = b.stage_count;
        rtci.pStages = b.stages;
        rtci.groupCount = group_n;
        rtci.pGroups = groups;
        rtci.maxPipelineRayRecursionDepth = depth;
        rtci.layout = c->global_layout;
        ok = c->vkCreateRayTracingPipelinesKHR(c->device, 0, 0, 1, &rtci, NULL, &pipe) == VX_VK_SUCCESS;
    }
    for (uint32_t i = 0; i < b.stage_count; i++) c->vkDestroyShaderModule(c->device, b.modules[i], NULL);
    if (!ok) return 0;

    /* Shader binding table: records are handle-aligned, each region starts base-aligned, and the
     * ray generation region's size equals its stride. */
    uint32_t hsz = c->rt_handle_size ? c->rt_handle_size : 32u;
    uint32_t halign = c->rt_handle_align ? c->rt_handle_align : 32u;
    uint32_t balign = c->rt_base_align ? c->rt_base_align : 64u;
    uint32_t record = vx_vk_align_u32(hsz, halign);
    uint32_t rgen_size = vx_vk_align_u32(record, balign);
    uint32_t miss_size = vx_vk_align_u32(record * miss_count, balign);
    uint32_t hit_size = vx_vk_align_u32(record * hit_count, balign);
    size_t sbt_sz = (size_t)rgen_size + miss_size + hit_size;
    vx_VkBuffer sbt_buf = 0;
    vx_VkDeviceMemory sbt_mem = 0;
    vx_VkDeviceAddress sbt_addr = 0;
    uint8_t* handles = (uint8_t*)malloc((size_t)hsz * group_n);
    void* mapped = NULL;
    ok = handles != NULL &&
        c->vkGetRayTracingShaderGroupHandlesKHR(c->device, pipe, 0, group_n, (size_t)hsz * group_n, handles) == VX_VK_SUCCESS &&
        vx_vk_alloc_raw_buf(c, sbt_sz + balign, VX_VK_BUFFER_USAGE_SHADER_BINDING_TABLE,
            VX_VK_MEMORY_PROPERTY_HOST_VISIBLE | VX_VK_MEMORY_PROPERTY_HOST_COHERENT,
            true, &sbt_buf, &sbt_mem, &sbt_addr) &&
        c->vkMapMemory(c->device, sbt_mem, 0, (vx_VkDeviceSize)(sbt_sz + balign), 0, &mapped) == VX_VK_SUCCESS;
    if (!ok) {
        free(handles);
        if (sbt_buf) { c->vkDestroyBuffer(c->device, sbt_buf, NULL); c->vkFreeMemory(c->device, sbt_mem, NULL); }
        c->vkDestroyPipeline(c->device, pipe, NULL);
        return 0;
    }
    /* The buffer's address only has the memory's alignment: start at the next base boundary. */
    uint64_t base = (sbt_addr + balign - 1u) / balign * balign;
    uint8_t* table = (uint8_t*)mapped + (size_t)(base - sbt_addr);
    memset(mapped, 0, sbt_sz + balign);
    memcpy(table, handles, hsz);
    for (uint32_t i = 0; i < miss_count; i++) {
        memcpy(table + rgen_size + (size_t)i * record, handles + (size_t)(1u + i) * hsz, hsz);
    }
    for (uint32_t i = 0; i < hit_count; i++) {
        memcpy(table + rgen_size + miss_size + (size_t)i * record, handles + (size_t)(1u + miss_count + i) * hsz, hsz);
    }
    c->vkUnmapMemory(c->device, sbt_mem);
    free(handles);

    uint32_t slot = c->pipe_count++;
    c->pipes[slot].alive = true;
    c->pipes[slot].pipe = pipe;
    c->pipes[slot].kind = 2;
    c->pipes[slot].sbt_buf = sbt_buf;
    c->pipes[slot].sbt_mem = sbt_mem;
    c->pipes[slot].rgen_region = (vx_VkStridedDeviceAddressRegionKHR){ base, rgen_size, rgen_size };
    c->pipes[slot].miss_region = miss_count ?
        (vx_VkStridedDeviceAddressRegionKHR){ base + rgen_size, record, miss_size } :
        (vx_VkStridedDeviceAddressRegionKHR){ 0, 0, 0 };
    c->pipes[slot].hit_region = hit_count ?
        (vx_VkStridedDeviceAddressRegionKHR){ base + rgen_size + miss_size, record, hit_size } :
        (vx_VkStridedDeviceAddressRegionKHR){ 0, 0, 0 };
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_pipeline(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        c->vkDeviceWaitIdle(c->device);
        c->vkDestroyPipeline(c->device, c->pipes[slot].pipe, NULL);
        if (c->pipes[slot].sbt_buf) {
            c->vkDestroyBuffer(c->device, c->pipes[slot].sbt_buf, NULL);
            c->vkFreeMemory(c->device, c->pipes[slot].sbt_mem, NULL);
        }
        c->pipes[slot].alive = false;
    }
}

/* ----- Hardware Raytracing Acceleration Structures (BLAS / TLAS) ----- */

static inline uint32_t vx_vk_create_blas(vx_vk_ctx* c, uint32_t vbuf_h, uint32_t vstride, uint32_t vcount, uint32_t ibuf_h, uint32_t icount, bool opaque) {
    if (!c || !c->has_accel_struct || !c->vkCreateAccelerationStructureKHR || !c->vkGetAccelerationStructureBuildSizesKHR) return 0;
    if (c->blas_count >= VX_VK_MAX_RES || vbuf_h == 0) return 0;
    uint32_t vs = (vbuf_h & 0x00FFFFFFu) - 1;
    if (vs >= c->buf_count || !c->buffers[vs].alive) return 0;

    vx_VkAccelerationStructureGeometryKHR geom = {0};
    geom.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM;
    geom.geometryType = 0u; /* TRIANGLES */
    geom.flags = opaque ? 1u /* OPAQUE */ : 0u;
    geom.geometry.triangles.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_TRIANGLES_DATA;
    geom.geometry.triangles.vertexFormat = VX_VK_FORMAT_R32G32B32_SFLOAT;
    geom.geometry.triangles.vertexData.deviceAddress = c->buffers[vs].dev_addr;
    geom.geometry.triangles.vertexStride = vstride;
    geom.geometry.triangles.maxVertex = vcount > 0 ? vcount - 1u : 0u;
    geom.geometry.triangles.indexType = (ibuf_h != 0 && icount > 0) ? 1u /* UINT32 */ : 1000165000u /* NONE */;
    if (ibuf_h != 0 && icount > 0) {
        uint32_t is = (ibuf_h & 0x00FFFFFFu) - 1;
        if (is < c->buf_count && c->buffers[is].alive) {
            geom.geometry.triangles.indexData.deviceAddress = c->buffers[is].dev_addr;
        }
    }

    uint32_t prim_count = (ibuf_h != 0 && icount > 0) ? (icount / 3u) : (vcount / 3u);
    if (prim_count == 0) prim_count = 1;

    vx_VkAccelerationStructureBuildGeometryInfoKHR bgi = {0};
    bgi.sType = VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_GEOM_INFO;
    bgi.type = 1u; /* BOTTOM_LEVEL */
    bgi.flags = 0x4u; /* PREFER_FAST_TRACE */
    bgi.geometryCount = 1;
    bgi.pGeometries = &geom;

    vx_VkAccelerationStructureBuildSizesInfoKHR sizes = { VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_SIZES_INFO, NULL, 0, 0, 0 };
    c->vkGetAccelerationStructureBuildSizesKHR(c->device, 1u /* DEVICE */, &bgi, &prim_count, &sizes);

    vx_VkBuffer sbuf = 0, scr_buf = 0;
    vx_VkDeviceMemory smem = 0, scr_mem = 0;
    if (!vx_vk_alloc_raw_buf(c, (size_t)sizes.accelerationStructureSize, VX_VK_BUFFER_USAGE_ACCEL_STORAGE,
            VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL, true, &sbuf, &smem, NULL)) return 0;
    if (!vx_vk_alloc_raw_buf(c, (size_t)sizes.buildScratchSize, VX_VK_BUFFER_USAGE_STORAGE,
            VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL, true, &scr_buf, &scr_mem, NULL)) {
        c->vkDestroyBuffer(c->device, sbuf, NULL);
        c->vkFreeMemory(c->device, smem, NULL);
        return 0;
    }

    vx_VkAccelerationStructureCreateInfoKHR asci = {0};
    asci.sType = VX_VK_STRUCTURE_TYPE_ACCEL_CREATE_INFO;
    asci.buffer = sbuf;
    asci.size = sizes.accelerationStructureSize;
    asci.type = 1u; /* BOTTOM_LEVEL */
    vx_VkAccelerationStructureKHR accel = 0;
    if (c->vkCreateAccelerationStructureKHR(c->device, &asci, NULL, &accel) != VX_VK_SUCCESS) {
        c->vkDestroyBuffer(c->device, sbuf, NULL); c->vkFreeMemory(c->device, smem, NULL);
        c->vkDestroyBuffer(c->device, scr_buf, NULL); c->vkFreeMemory(c->device, scr_mem, NULL);
        return 0;
    }

    vx_VkAccelerationStructureDeviceAddressInfoKHR dai = { VX_VK_STRUCTURE_TYPE_ACCEL_DEV_ADDR_INFO, NULL, accel };
    vx_VkDeviceAddress addr = c->vkGetAccelerationStructureDeviceAddressKHR(c->device, &dai);

    uint32_t slot = c->blas_count++;
    c->blases[slot].alive = true;
    c->blases[slot].accel = accel;
    c->blases[slot].storage_buf = sbuf;
    c->blases[slot].storage_mem = smem;
    c->blases[slot].scratch_buf = scr_buf;
    c->blases[slot].scratch_mem = scr_mem;
    c->blases[slot].dev_addr = addr;
    c->blases[slot].vert_buf_handle = vbuf_h;
    c->blases[slot].vert_stride = vstride;
    c->blases[slot].vert_count = vcount;
    c->blases[slot].idx_buf_handle = ibuf_h;
    c->blases[slot].idx_count = icount;
    c->blases[slot].opaque = opaque;
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_blas(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->blas_count && c->blases[slot].alive) {
        c->vkDeviceWaitIdle(c->device);
        if (c->vkDestroyAccelerationStructureKHR && c->blases[slot].accel)
            c->vkDestroyAccelerationStructureKHR(c->device, c->blases[slot].accel, NULL);
        c->vkDestroyBuffer(c->device, c->blases[slot].storage_buf, NULL);
        c->vkFreeMemory(c->device, c->blases[slot].storage_mem, NULL);
        c->vkDestroyBuffer(c->device, c->blases[slot].scratch_buf, NULL);
        c->vkFreeMemory(c->device, c->blases[slot].scratch_mem, NULL);
        c->blases[slot].alive = false;
    }
}

static inline uint32_t vx_vk_create_tlas(vx_vk_ctx* c, uint32_t max_instances) {
    if (!c || !c->has_accel_struct || !c->vkCreateAccelerationStructureKHR || !c->vkGetAccelerationStructureBuildSizesKHR) return 0;
    if (c->tlas_count >= VX_VK_MAX_RES) return 0;
    uint32_t max_inst = max_instances > 0 ? max_instances : 1u;

    vx_VkBuffer ibuf = 0;
    vx_VkDeviceMemory imem = 0;
    vx_VkDeviceAddress iaddr = 0;
    if (!vx_vk_alloc_raw_buf(c, (size_t)max_inst * sizeof(vx_VkAccelerationStructureInstanceKHR),
            VX_VK_BUFFER_USAGE_ACCEL_BUILD_IN,
            VX_VK_MEMORY_PROPERTY_HOST_VISIBLE | VX_VK_MEMORY_PROPERTY_HOST_COHERENT,
            true, &ibuf, &imem, &iaddr)) return 0;

    vx_VkAccelerationStructureGeometryKHR geom = {0};
    geom.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM;
    geom.geometryType = 2u; /* INSTANCES */
    geom.geometry.instances.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_INSTANCES_DATA;
    geom.geometry.instances.data.deviceAddress = iaddr;

    vx_VkAccelerationStructureBuildGeometryInfoKHR bgi = {0};
    bgi.sType = VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_GEOM_INFO;
    bgi.type = 0u; /* TOP_LEVEL */
    bgi.flags = 0x4u;
    bgi.geometryCount = 1;
    bgi.pGeometries = &geom;

    vx_VkAccelerationStructureBuildSizesInfoKHR sizes = { VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_SIZES_INFO, NULL, 0, 0, 0 };
    c->vkGetAccelerationStructureBuildSizesKHR(c->device, 1u, &bgi, &max_inst, &sizes);

    vx_VkBuffer sbuf = 0, scr_buf = 0;
    vx_VkDeviceMemory smem = 0, scr_mem = 0;
    if (!vx_vk_alloc_raw_buf(c, (size_t)sizes.accelerationStructureSize, VX_VK_BUFFER_USAGE_ACCEL_STORAGE,
            VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL, true, &sbuf, &smem, NULL) ||
        !vx_vk_alloc_raw_buf(c, (size_t)sizes.buildScratchSize, VX_VK_BUFFER_USAGE_STORAGE,
            VX_VK_MEMORY_PROPERTY_DEVICE_LOCAL, true, &scr_buf, &scr_mem, NULL)) {
        c->vkDestroyBuffer(c->device, ibuf, NULL); c->vkFreeMemory(c->device, imem, NULL);
        if (sbuf) { c->vkDestroyBuffer(c->device, sbuf, NULL); c->vkFreeMemory(c->device, smem, NULL); }
        return 0;
    }

    vx_VkAccelerationStructureCreateInfoKHR asci = {0};
    asci.sType = VX_VK_STRUCTURE_TYPE_ACCEL_CREATE_INFO;
    asci.buffer = sbuf;
    asci.size = sizes.accelerationStructureSize;
    asci.type = 0u; /* TOP_LEVEL */
    vx_VkAccelerationStructureKHR accel = 0;
    if (c->vkCreateAccelerationStructureKHR(c->device, &asci, NULL, &accel) != VX_VK_SUCCESS) {
        c->vkDestroyBuffer(c->device, ibuf, NULL); c->vkFreeMemory(c->device, imem, NULL);
        c->vkDestroyBuffer(c->device, sbuf, NULL); c->vkFreeMemory(c->device, smem, NULL);
        c->vkDestroyBuffer(c->device, scr_buf, NULL); c->vkFreeMemory(c->device, scr_mem, NULL);
        return 0;
    }

    uint32_t slot = c->tlas_count++;
    c->tlases[slot].alive = true;
    c->tlases[slot].accel = accel;
    c->tlases[slot].storage_buf = sbuf;
    c->tlases[slot].storage_mem = smem;
    c->tlases[slot].scratch_buf = scr_buf;
    c->tlases[slot].scratch_mem = scr_mem;
    c->tlases[slot].inst_buf = ibuf;
    c->tlases[slot].inst_mem = imem;
    c->tlases[slot].inst_addr = iaddr;
    c->tlases[slot].max_instances = max_inst;

    if (c->bindless_set) {
        vx_VkWriteDescriptorSetAccelerationStructureKHR was = {
            VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET_ACCEL, NULL, 1, &accel
        };
        vx_VkWriteDescriptorSet wd = {0};
        wd.sType = VX_VK_STRUCTURE_TYPE_WRITE_DESC_SET;
        wd.pNext = &was;
        wd.dstSet = c->bindless_set;
        wd.dstBinding = 3;
        wd.dstArrayElement = slot;
        wd.descriptorCount = 1;
        wd.descriptorType = VX_VK_DESCRIPTOR_TYPE_ACCEL_STRUCT;
        c->vkUpdateDescriptorSets(c->device, 1, &wd, 0, NULL);
    }
    return vx_vk_pack(slot + 1, 1);
}

static inline void vx_vk_destroy_tlas(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->tlas_count && c->tlases[slot].alive) {
        c->vkDeviceWaitIdle(c->device);
        if (c->vkDestroyAccelerationStructureKHR && c->tlases[slot].accel)
            c->vkDestroyAccelerationStructureKHR(c->device, c->tlases[slot].accel, NULL);
        c->vkDestroyBuffer(c->device, c->tlases[slot].storage_buf, NULL);
        c->vkFreeMemory(c->device, c->tlases[slot].storage_mem, NULL);
        c->vkDestroyBuffer(c->device, c->tlases[slot].scratch_buf, NULL);
        c->vkFreeMemory(c->device, c->tlases[slot].scratch_mem, NULL);
        c->vkDestroyBuffer(c->device, c->tlases[slot].inst_buf, NULL);
        c->vkFreeMemory(c->device, c->tlases[slot].inst_mem, NULL);
        c->tlases[slot].alive = false;
    }
}

/* ----- Swapchain / Surfaces (X11 + Wayland) ----- */

/* ----- Submission timeline -----
 * Every submit is one batch with its own fence; batch v lives in batches[v % VX_VK_MAX_BATCHES].
 * completed_value only advances in submission order. */

static inline uint64_t vx_vk_poll(vx_vk_ctx* c) {
    if (!c || !c->device) return 0;
    while (c->completed_value < c->submitted_value) {
        uint64_t next = c->completed_value + 1;
        vx_vk_batch* b = &c->batches[next % VX_VK_MAX_BATCHES];
        if (b->value == next && b->fence && c->vkGetFenceStatus(c->device, b->fence) != VX_VK_SUCCESS) break;
        c->completed_value = next;
    }
    for (uint32_t i = 0; i < VX_VK_MAX_LISTS; i++) {
        if (c->lists[i].state == 2 && c->lists[i].value <= c->completed_value) c->lists[i].state = 0;
    }
    return c->completed_value;
}

/* Waits until submission v (and all earlier ones) finished: 0 = done, 1 = timeout, 2 = error. */
static inline uint32_t vx_vk_wait_value(vx_vk_ctx* c, uint64_t v, uint64_t timeout_ns) {
    if (!c || !c->device || v > c->submitted_value) return 2;
    if (v <= c->completed_value) return 0;
    vx_VkFence fences[VX_VK_MAX_BATCHES];
    uint32_t nf = 0;
    for (uint64_t x = c->completed_value + 1; x <= v && nf < VX_VK_MAX_BATCHES; x++) {
        vx_vk_batch* b = &c->batches[x % VX_VK_MAX_BATCHES];
        if (b->value == x && b->fence) fences[nf++] = b->fence;
    }
    if (nf > 0) {
        vx_VkResult r = c->vkWaitForFences(c->device, nf, fences, 1u, timeout_ns);
        if (r == 2 /* VK_TIMEOUT */) return 1;
        if (r != VX_VK_SUCCESS) return 2;
    }
    vx_vk_poll(c);
    return 0;
}

static inline uint64_t vx_vk_completed_value(vx_vk_ctx* c) { return vx_vk_poll(c); }

/* Submits raw command buffers (possibly none) as the next batch. When uses_swap is set and an acquired
 * swapchain image is pending, the batch waits for the acquire and signals that image's
 * render-done semaphore. Returns the batch value, or 0 on failure. */
static inline uint64_t vx_vk_submit_raw(vx_vk_ctx* c, const vx_VkCommandBuffer* cbs, uint32_t n, bool uses_swap) {
    uint64_t v = c->submitted_value + 1;
    vx_vk_batch* b = &c->batches[v % VX_VK_MAX_BATCHES];
    if (b->value != 0 && b->value > c->completed_value) {
        if (vx_vk_wait_value(c, b->value, 0xFFFFFFFFFFFFFFFFULL) != 0) return 0;
    }
    if (!b->fence) {
        vx_VkFenceCreateInfo fci = { VX_VK_STRUCTURE_TYPE_FENCE_CREATE_INFO, NULL, 0 };
        if (c->vkCreateFence(c->device, &fci, NULL, &b->fence) != VX_VK_SUCCESS) { b->fence = 0; return 0; }
    } else {
        c->vkResetFences(c->device, 1, &b->fence);
    }
    vx_VkFlags wait_stage = 0x0400u; /* COLOR_ATTACHMENT_OUTPUT */
    vx_VkSubmitInfo si = {0};
    si.sType = VX_VK_STRUCTURE_TYPE_SUBMIT_INFO;
    si.commandBufferCount = n;
    si.pCommandBuffers = n > 0 ? cbs : NULL;
    int32_t acq = -1;
    if (uses_swap && c->pending_acquire >= 0 && c->cur_swap_idx < 8) {
        acq = c->pending_acquire;
        si.waitSemaphoreCount = 1;
        si.pWaitSemaphores = &c->acquire_sems[acq];
        si.pWaitDstStageMask = &wait_stage;
        si.signalSemaphoreCount = 1;
        si.pSignalSemaphores = &c->render_done_sems[c->cur_swap_idx];
    }
    if (c->vkQueueSubmit(c->queue, 1, &si, b->fence) != VX_VK_SUCCESS) return 0;
    if (acq >= 0) {
        c->acquire_vals[acq] = v;
        c->pending_acquire = -1;
    }
    b->value = v;
    c->submitted_value = v;
    return v;
}

static inline bool vx_vk_rebuild_swapchain(vx_vk_ctx* c, uint32_t w, uint32_t h) {
    if (!c || !c->surface || !c->vkCreateSwapchainKHR) return false;
    c->vkDeviceWaitIdle(c->device);
    vx_vk_poll(c);
    for (uint32_t i = 0; i < c->swap_img_count; i++) {
        if (c->swap_views[i]) c->vkDestroyImageView(c->device, c->swap_views[i], NULL);
        c->swap_views[i] = 0;
    }
    if (c->swapchain) {
        c->vkDestroySwapchainKHR(c->device, c->swapchain, NULL);
        c->swapchain = 0;
    }
    vx_VkSurfaceCapabilitiesKHR caps = {0};
    if (c->vkGetPhysicalDeviceSurfaceCapabilitiesKHR(c->phys, c->surface, &caps) != VX_VK_SUCCESS) return false;
    uint32_t sw = (caps.currentExtent.width != 0xFFFFFFFFu && caps.currentExtent.width > 0) ? caps.currentExtent.width : (w > 0 ? w : 800u);
    uint32_t sh = (caps.currentExtent.height != 0xFFFFFFFFu && caps.currentExtent.height > 0) ? caps.currentExtent.height : (h > 0 ? h : 600u);
    if (caps.minImageExtent.width > 0 && sw < caps.minImageExtent.width) sw = caps.minImageExtent.width;
    if (caps.maxImageExtent.width > 0 && sw > caps.maxImageExtent.width) sw = caps.maxImageExtent.width;
    if (caps.minImageExtent.height > 0 && sh < caps.minImageExtent.height) sh = caps.minImageExtent.height;
    if (caps.maxImageExtent.height > 0 && sh > caps.maxImageExtent.height) sh = caps.maxImageExtent.height;
    if (sw == 0 || sh == 0) return false;
    uint32_t img_cnt = caps.minImageCount + 1;
    if (caps.maxImageCount > 0 && img_cnt > caps.maxImageCount) img_cnt = caps.maxImageCount;
    if (img_cnt > 8) img_cnt = 8;

    /* Pick supported surface format (prefer B8G8R8A8_UNORM) */
    uint32_t chosen_fmt = VX_VK_FORMAT_B8G8R8A8_UNORM;
    uint32_t chosen_cs = 0;
    if (c->vkGetPhysicalDeviceSurfaceFormatsKHR) {
        uint32_t fc = 0;
        c->vkGetPhysicalDeviceSurfaceFormatsKHR(c->phys, c->surface, &fc, NULL);
        if (fc > 0) {
            if (fc > 32) fc = 32;
            vx_VkSurfaceFormatKHR fmts[32];
            c->vkGetPhysicalDeviceSurfaceFormatsKHR(c->phys, c->surface, &fc, fmts);
            chosen_fmt = fmts[0].format;
            chosen_cs = fmts[0].colorSpace;
            const uint32_t preferred[2] = { VX_VK_FORMAT_B8G8R8A8_UNORM, 37u /* R8G8B8A8_UNORM */ };
            bool found = false;
            for (uint32_t p = 0; p < 2 && !found; p++) {
                for (uint32_t i = 0; i < fc && !found; i++) {
                    if (fmts[i].format == preferred[p]) {
                        chosen_fmt = fmts[i].format;
                        chosen_cs = fmts[i].colorSpace;
                        found = true;
                    }
                }
            }
        }
    }
    c->swap_format = chosen_fmt;

    /* Pick supported present mode */
    uint32_t pm = 2u; /* FIFO always supported */
    if (c->swap_present_mode != 0 && c->vkGetPhysicalDeviceSurfacePresentModesKHR) {
        uint32_t want = (c->swap_present_mode == 1u) ? 1u /* MAILBOX */ : 0u /* IMMEDIATE */;
        uint32_t pc = 0;
        c->vkGetPhysicalDeviceSurfacePresentModesKHR(c->phys, c->surface, &pc, NULL);
        if (pc > 0) {
            if (pc > 16) pc = 16;
            uint32_t pms[16];
            c->vkGetPhysicalDeviceSurfacePresentModesKHR(c->phys, c->surface, &pc, pms);
            for (uint32_t i = 0; i < pc; i++) {
                if (pms[i] == want) { pm = want; break; }
            }
        }
    }

    vx_VkSwapchainCreateInfoKHR sci = {0};
    sci.sType = VX_VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO;
    sci.surface = c->surface;
    sci.minImageCount = img_cnt;
    sci.imageFormat = chosen_fmt;
    sci.imageColorSpace = chosen_cs;
    sci.imageExtent.width = sw;
    sci.imageExtent.height = sh;
    sci.imageArrayLayers = 1;
    sci.imageUsage = 0x10u; /* COLOR_ATTACHMENT_BIT */
    sci.imageSharingMode = 0;
    sci.preTransform = caps.currentTransform ? caps.currentTransform : 1u;
    sci.compositeAlpha = 1u; /* OPAQUE */
    if (c->swap_transparent) {
        /* Premultiplied, else post-multiplied, else whatever the window system does; a surface with
         * none of these stays opaque. */
        const uint32_t modes[3] = { 2u /* PRE_MULTIPLIED */, 4u /* POST_MULTIPLIED */, 8u /* INHERIT */ };
        for (uint32_t i = 0; i < 3; i++) {
            if (caps.supportedCompositeAlpha & modes[i]) { sci.compositeAlpha = modes[i]; break; }
        }
    }
    sci.presentMode = pm;
    sci.clipped = 1;

    if (c->vkCreateSwapchainKHR(c->device, &sci, NULL, &c->swapchain) != VX_VK_SUCCESS) return false;
    c->swap_w = sw;
    c->swap_h = sh;
    uint32_t cnt = 8;
    c->vkGetSwapchainImagesKHR(c->device, c->swapchain, &cnt, c->swap_images);
    c->swap_img_count = cnt;
    for (uint32_t i = 0; i < cnt; i++) {
        vx_VkImageViewCreateInfo ivci = {0};
        ivci.sType = VX_VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
        ivci.image = c->swap_images[i];
        ivci.viewType = 1u;
        ivci.format = chosen_fmt;
        ivci.subresourceRange.aspectMask = 1u;
        ivci.subresourceRange.levelCount = 1;
        ivci.subresourceRange.layerCount = 1;
        c->vkCreateImageView(c->device, &ivci, NULL, &c->swap_views[i]);
    }
    return true;
}

/* The swapchain's format as a `gpu.backend.format_code`. */
static inline uint32_t vx_vk_surface_format(const vx_vk_ctx* c) {
    switch (c ? c->swap_format : 0u) {
        case 37u: return 0u;  /* R8G8B8A8_UNORM */
        case 43u: return 1u;  /* R8G8B8A8_SRGB */
        case 50u: return 16u; /* B8G8R8A8_SRGB */
        case 64u: return 15u; /* A2B10G10R10_UNORM_PACK32 */
        default: return 2u;   /* B8G8R8A8_UNORM */
    }
}

static inline uint32_t vx_vk_create_surface(vx_vk_ctx* c, uint32_t kind, size_t dpy, size_t win, uint32_t w, uint32_t h, uint32_t present_mode,
                                            bool transparent) {
    if (!c || dpy == 0 || win == 0) return 0;
    c->swap_present_mode = present_mode;
    c->swap_transparent = transparent;
    if (kind == 1u) {
        if (!c->vkCreateXlibSurfaceKHR) return 0;
        vx_VkXlibSurfaceCreateInfoKHR xci = { VX_VK_STRUCTURE_TYPE_XLIB_SURFACE_INFO, NULL, 0, (void*)(uintptr_t)dpy, (unsigned long)win };
        if (c->vkCreateXlibSurfaceKHR(c->instance, &xci, NULL, &c->surface) != VX_VK_SUCCESS) return 0;
    } else if (kind == 2u) {
        if (!c->vkCreateWaylandSurfaceKHR) return 0;
        vx_VkWaylandSurfaceCreateInfoKHR wci = { VX_VK_STRUCTURE_TYPE_WAYLAND_SURFACE_INFO, NULL, 0, (void*)(uintptr_t)dpy, (void*)(uintptr_t)win };
        if (c->vkCreateWaylandSurfaceKHR(c->instance, &wci, NULL, &c->surface) != VX_VK_SUCCESS) return 0;
    } else if (kind == 3u) {
        if (!c->vkCreateWin32SurfaceKHR) return 0;
        vx_VkWin32SurfaceCreateInfoKHR wci = { VX_VK_STRUCTURE_TYPE_WIN32_SURFACE_INFO, NULL, 0, (void*)(uintptr_t)dpy, (void*)(uintptr_t)win };
        if (c->vkCreateWin32SurfaceKHR(c->instance, &wci, NULL, &c->surface) != VX_VK_SUCCESS) return 0;
#if defined(__APPLE__)
    } else if (kind == 4u) {
        /* Cocoa: `win` is the NSView; back it with a CAMetalLayer for VK_EXT_metal_surface. */
        if (!c->vkCreateMetalSurfaceEXT || !vx_objc_load()) return 0;
        void* pool = vx_objc_pool_push();
        vx_id view = (vx_id)(uintptr_t)win;
        vx_id layer = vx_objc_retain(VX_MSG0(vx_id, VX_CLS("CAMetalLayer"), "layer"));
        if (layer) {
            vx_id nswin = VX_MSG0(vx_id, view, "window");
            double scale = nswin ? VX_MSG0(double, nswin, "backingScaleFactor") : 1.0;
            VX_MSG1(void, layer, "setContentsScale:", double, scale > 0.0 ? scale : 1.0);
            VX_MSG1(void, view, "setLayer:", vx_id, layer);
            VX_MSG1(void, view, "setWantsLayer:", bool, true);
        }
        vx_objc_pool_pop(pool);
        if (!layer) return 0;
        c->metal_layer = layer;
        c->metal_view = vx_objc_retain(view);
        vx_VkMetalSurfaceCreateInfoEXT mci = { VX_VK_STRUCTURE_TYPE_METAL_SURFACE_INFO, NULL, 0, layer };
        if (c->vkCreateMetalSurfaceEXT(c->instance, &mci, NULL, &c->surface) != VX_VK_SUCCESS) {
            vx_vk_destroy_surface(c);
            return 0;
        }
#endif
    } else {
        return 0;
    }
    vx_VkSemaphoreCreateInfo smci = { VX_VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO, NULL, 0 };
    for (uint32_t i = 0; i < 9; i++) {
        c->vkCreateSemaphore(c->device, &smci, NULL, &c->acquire_sems[i]);
        c->acquire_vals[i] = 0;
    }
    for (uint32_t i = 0; i < 8; i++) c->vkCreateSemaphore(c->device, &smci, NULL, &c->render_done_sems[i]);
    c->acquire_ring = 0;
    c->pending_acquire = -1;
    if (!vx_vk_rebuild_swapchain(c, w, h)) {
        vx_vk_destroy_surface(c);
        return 0;
    }
    return vx_vk_pack(1, 1);
}

static inline bool vx_vk_acquire_frame(vx_vk_ctx* c, uint32_t* out_idx) {
    if (!c || !c->swapchain || !c->vkAcquireNextImageKHR) return false;
    if (c->pending_acquire >= 0) return false; /* the previous frame was never presented */
    uint32_t k = c->acquire_ring % 9u;
    c->acquire_ring++;
    /* The semaphore is free again once the submission that waited on it finished. */
    if (c->acquire_vals[k] > c->completed_value &&
        vx_vk_wait_value(c, c->acquire_vals[k], 0xFFFFFFFFFFFFFFFFULL) != 0) return false;
    uint32_t idx = 0;
    vx_VkResult r = c->vkAcquireNextImageKHR(c->device, c->swapchain, 0xFFFFFFFFFFFFFFFFULL, c->acquire_sems[k], 0, &idx);
    if (r == VX_VK_ERROR_OUT_OF_DATE_KHR) {
        if (!vx_vk_rebuild_swapchain(c, c->swap_w, c->swap_h)) return false;
        r = c->vkAcquireNextImageKHR(c->device, c->swapchain, 0xFFFFFFFFFFFFFFFFULL, c->acquire_sems[k], 0, &idx);
    }
    if (r != VX_VK_SUCCESS && r != VX_VK_SUBOPTIMAL_KHR) return false;
    c->cur_swap_idx = idx;
    c->has_acquired_swap = true;
    c->pending_acquire = (int32_t)k;
    *out_idx = idx;
    return true;
}

static inline bool vx_vk_present_frame(vx_vk_ctx* c, uint32_t img_idx) {
    if (!c || !c->swapchain || !c->vkQueuePresentKHR || img_idx >= 8) return false;
    /* Nothing rendered to the image: still hand the acquire over to the present. */
    if (c->pending_acquire >= 0 && vx_vk_submit_raw(c, NULL, 0, true) == 0) return false;
    vx_VkPresentInfoKHR pi = {0};
    pi.sType = VX_VK_STRUCTURE_TYPE_PRESENT_INFO;
    pi.waitSemaphoreCount = 1;
    pi.pWaitSemaphores = &c->render_done_sems[img_idx];
    pi.swapchainCount = 1;
    pi.pSwapchains = &c->swapchain;
    pi.pImageIndices = &img_idx;
    vx_VkResult r = c->vkQueuePresentKHR(c->queue, &pi);
    c->has_acquired_swap = false;
    if (r == VX_VK_ERROR_OUT_OF_DATE_KHR || r == VX_VK_SUBOPTIMAL_KHR) {
        (void)vx_vk_rebuild_swapchain(c, c->swap_w, c->swap_h);
        return true;
    }
    return (r == VX_VK_SUCCESS);
}

static inline void vx_vk_destroy_surface(vx_vk_ctx* c) {
    if (!c) return;
    if (c->device) {
        c->vkDeviceWaitIdle(c->device);
        for (uint32_t i = 0; i < c->swap_img_count; i++) {
            if (c->swap_views[i]) c->vkDestroyImageView(c->device, c->swap_views[i], NULL);
            c->swap_views[i] = 0;
        }
        c->swap_img_count = 0;
        if (c->swapchain && c->vkDestroySwapchainKHR) {
            c->vkDestroySwapchainKHR(c->device, c->swapchain, NULL);
            c->swapchain = 0;
        }
        for (uint32_t i = 0; i < 9; i++) {
            if (c->acquire_sems[i]) { c->vkDestroySemaphore(c->device, c->acquire_sems[i], NULL); c->acquire_sems[i] = 0; }
            c->acquire_vals[i] = 0;
        }
        for (uint32_t i = 0; i < 8; i++) {
            if (c->render_done_sems[i]) { c->vkDestroySemaphore(c->device, c->render_done_sems[i], NULL); c->render_done_sems[i] = 0; }
        }
        c->pending_acquire = -1;
        vx_vk_poll(c);
    }
    if (c->surface && c->vkDestroySurfaceKHR) {
        c->vkDestroySurfaceKHR(c->instance, c->surface, NULL);
        c->surface = 0;
    }
#if defined(__APPLE__)
    if (c->metal_view) {
        VX_MSG1(void, c->metal_view, "setLayer:", vx_id, NULL);
        vx_objc_release(c->metal_view);
        c->metal_view = NULL;
    }
    vx_objc_release(c->metal_layer);
    c->metal_layer = NULL;
#endif
}

/* ----- Command Recording & Submission ----- */

/* Command lists are identified by (generation << 8) | (slot + 1); a stale id never aliases a
 * reused slot. Only lists in the recording state are returned. */
static inline vx_vk_cmdlist* vx_vk_list(vx_vk_ctx* c, uint32_t cmd) {
    if (!c || cmd == 0) return NULL;
    uint32_t slot = (cmd & 0xFFu) - 1u;
    if (slot >= VX_VK_MAX_LISTS) return NULL;
    vx_vk_cmdlist* L = &c->lists[slot];
    if (L->state != 1 || L->gen != (cmd >> 8)) return NULL;
    return L;
}

static inline uint32_t vx_vk_cmd_begin(vx_vk_ctx* c) {
    if (!c || !c->device) return 0;
    vx_vk_poll(c);
    int32_t slot = -1;
    for (uint32_t i = 0; i < VX_VK_MAX_LISTS && slot < 0; i++) {
        if (c->lists[i].state == 0) slot = (int32_t)i;
    }
    if (slot < 0 && c->completed_value < c->submitted_value) {
        /* Every list is in flight or recording: wait for the oldest submission. */
        (void)vx_vk_wait_value(c, c->completed_value + 1, 0xFFFFFFFFFFFFFFFFULL);
        for (uint32_t i = 0; i < VX_VK_MAX_LISTS && slot < 0; i++) {
            if (c->lists[i].state == 0) slot = (int32_t)i;
        }
    }
    if (slot < 0) return 0;
    vx_vk_cmdlist* L = &c->lists[slot];
    if (!L->pool) {
        vx_VkCommandPoolCreateInfo cpci = {0};
        cpci.sType = VX_VK_STRUCTURE_TYPE_CMD_POOL_INFO;
        cpci.flags = 1u; /* TRANSIENT_BIT */
        cpci.queueFamilyIndex = c->queue_family;
        if (c->vkCreateCommandPool(c->device, &cpci, NULL, &L->pool) != VX_VK_SUCCESS) { L->pool = 0; return 0; }
        vx_VkCommandBufferAllocateInfo cbai = {0};
        cbai.sType = VX_VK_STRUCTURE_TYPE_CMD_BUF_ALLOC_INFO;
        cbai.commandPool = L->pool;
        cbai.level = 0;
        cbai.commandBufferCount = 1;
        if (c->vkAllocateCommandBuffers(c->device, &cbai, &L->cb) != VX_VK_SUCCESS) return 0;
    } else {
        c->vkResetCommandPool(c->device, L->pool, 0);
    }
    vx_VkCommandBufferBeginInfo bi = { VX_VK_STRUCTURE_TYPE_CMD_BUF_BEGIN_INFO, NULL, 1u /* ONE_TIME_SUBMIT */, NULL };
    if (c->vkBeginCommandBuffer(L->cb, &bi) != VX_VK_SUCCESS) return 0;
    L->gen = (L->gen % 0xFFFFFFu) + 1u;
    L->state = 1;
    L->value = 0;
    L->active_color_tex = 0;
    L->active_resolve_tex = 0;
    L->bound_rt_pipe = 0;
    L->uses_swap = false;
    return (L->gen << 8) | (uint32_t)(slot + 1);
}

static inline void vx_vk_cmd_discard(vx_vk_ctx* c, uint32_t cmd) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L) return;
    c->vkEndCommandBuffer(L->cb);
    L->state = 0;
}

/* Vex LoadOp (Clear, Load, DontCare) / StoreOp (Store, DontCare) -> Vulkan. */
static inline uint32_t vx_vk_load_op(uint32_t op) { return op == 0 ? 1u : (op == 1 ? 0u : 2u); }
static inline uint32_t vx_vk_store_op(uint32_t op) { return op == 0 ? 0u : 1u; }

static inline void vx_vk_cmd_begin_render_pass(
    vx_vk_ctx* c, uint32_t cmd,
    uint32_t color_tex_id, uint32_t color_load, uint32_t color_store, float r, float g, float b, float a,
    uint32_t resolve_tex_id,
    uint32_t depth_tex_id, uint32_t depth_load, uint32_t depth_store, float depth_val,
    uint32_t stencil_load, uint32_t stencil_store, uint32_t stencil_val
) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L || !c->vkCmdBeginRendering) return;
    vx_VkImageView color_view = 0;
    uint32_t rw = 0, rh = 0;

    if ((color_tex_id & 0xFF000000u) == VX_VK_SWAPCHAIN_TEX_BASE) {
        uint32_t idx = color_tex_id & 0x00FFFFFFu;
        if (idx >= c->swap_img_count) return;
        vx_vk_transition_image(c, L->cb, c->swap_images[idx], 1u, VX_VK_IMAGE_LAYOUT_UNDEFINED, VX_VK_IMAGE_LAYOUT_COLOR_ATTACH);
        color_view = c->swap_views[idx];
        rw = c->swap_w;
        rh = c->swap_h;
        L->uses_swap = true;
    } else {
        vx_vk_tex_slot* t = vx_vk_tex(c, color_tex_id);
        if (!t || !t->rt_view) return;
        vx_vk_transition_image(c, L->cb, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_COLOR_ATTACH);
        t->layout = VX_VK_IMAGE_LAYOUT_COLOR_ATTACH;
        color_view = t->rt_view;
        rw = t->width;
        rh = t->height;
    }
    L->active_color_tex = color_tex_id;

    vx_VkRenderingAttachmentInfo catt = {0};
    catt.sType = VX_VK_STRUCTURE_TYPE_RENDERING_ATTACH_INFO;
    catt.imageView = color_view;
    catt.imageLayout = VX_VK_IMAGE_LAYOUT_COLOR_ATTACH;
    catt.loadOp = vx_vk_load_op(color_load);
    catt.storeOp = vx_vk_store_op(color_store);
    catt.clearValue.float32[0] = r;
    catt.clearValue.float32[1] = g;
    catt.clearValue.float32[2] = b;
    catt.clearValue.float32[3] = a;
    L->active_resolve_tex = 0;
    vx_vk_tex_slot* rt = vx_vk_tex(c, resolve_tex_id);
    if (rt && rt->rt_view) {
        vx_vk_transition_image(c, L->cb, rt->img, rt->aspect, rt->layout, VX_VK_IMAGE_LAYOUT_COLOR_ATTACH);
        rt->layout = VX_VK_IMAGE_LAYOUT_COLOR_ATTACH;
        catt.resolveMode = 0x2u; /* AVERAGE */
        catt.resolveImageView = rt->rt_view;
        catt.resolveImageLayout = VX_VK_IMAGE_LAYOUT_COLOR_ATTACH;
        L->active_resolve_tex = resolve_tex_id;
    }

    vx_VkRenderingAttachmentInfo datt = {0};
    vx_VkRenderingAttachmentInfo satt = {0};
    const vx_VkRenderingAttachmentInfo* pdatt = NULL;
    const vx_VkRenderingAttachmentInfo* psatt = NULL;
    vx_vk_tex_slot* dt = vx_vk_tex(c, depth_tex_id);
    if (dt && dt->rt_view && vx_vk_fmt_is_depth(dt->fmt_enum)) {
        vx_vk_transition_image(c, L->cb, dt->img, dt->aspect, dt->layout, VX_VK_IMAGE_LAYOUT_DEPTH_ATTACH);
        dt->layout = VX_VK_IMAGE_LAYOUT_DEPTH_ATTACH;
        datt.sType = VX_VK_STRUCTURE_TYPE_RENDERING_ATTACH_INFO;
        datt.imageView = dt->rt_view;
        datt.imageLayout = VX_VK_IMAGE_LAYOUT_DEPTH_ATTACH;
        datt.loadOp = vx_vk_load_op(depth_load);
        datt.storeOp = vx_vk_store_op(depth_store);
        datt.clearValue.depthStencil.depth = depth_val;
        pdatt = &datt;
        if (vx_vk_fmt_has_stencil(dt->fmt_enum)) {
            satt = datt;
            satt.loadOp = vx_vk_load_op(stencil_load);
            satt.storeOp = vx_vk_store_op(stencil_store);
            satt.clearValue.depthStencil.depth = 0.0f;
            satt.clearValue.depthStencil.stencil = stencil_val;
            psatt = &satt;
        }
    }

    vx_VkRenderingInfo ri = {0};
    ri.sType = VX_VK_STRUCTURE_TYPE_RENDERING_INFO;
    ri.renderArea.extent.width = rw;
    ri.renderArea.extent.height = rh;
    ri.layerCount = 1;
    ri.colorAttachmentCount = 1;
    ri.pColorAttachments = &catt;
    ri.pDepthAttachment = pdatt;
    ri.pStencilAttachment = psatt;
    c->vkCmdBeginRendering(L->cb, &ri);

    vx_VkViewport vp = { 0.0f, (float)rh, (float)rw, -(float)rh, 0.0f, 1.0f };
    vx_VkRect2D sc = { {0, 0}, {rw, rh} };
    c->vkCmdSetViewport(L->cb, 0, 1, &vp);
    c->vkCmdSetScissor(L->cb, 0, 1, &sc);
}

static inline void vx_vk_cmd_end_render_pass(vx_vk_ctx* c, uint32_t cmd) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L || !c->vkCmdEndRendering) return;
    c->vkCmdEndRendering(L->cb);
    if ((L->active_color_tex & 0xFF000000u) == VX_VK_SWAPCHAIN_TEX_BASE) {
        uint32_t idx = L->active_color_tex & 0x00FFFFFFu;
        if (idx < c->swap_img_count) {
            vx_vk_transition_image(c, L->cb, c->swap_images[idx], 1u, VX_VK_IMAGE_LAYOUT_COLOR_ATTACH, VX_VK_IMAGE_LAYOUT_PRESENT_SRC);
        }
    } else {
        vx_vk_tex_slot* t = vx_vk_tex(c, L->active_color_tex);
        if (t) {
            vx_vk_transition_image(c, L->cb, t->img, t->aspect, t->layout, t->rest);
            t->layout = t->rest;
        }
    }
    vx_vk_tex_slot* rt = vx_vk_tex(c, L->active_resolve_tex);
    if (rt) {
        vx_vk_transition_image(c, L->cb, rt->img, rt->aspect, rt->layout, rt->rest);
        rt->layout = rt->rest;
    }
    L->active_color_tex = 0;
    L->active_resolve_tex = 0;
}

static inline void vx_vk_cmd_barrier(vx_vk_ctx* c, uint32_t cmd, uint32_t kind) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L) return;
    vx_VkFlags src_stage = 0x00010000u; /* ALL_COMMANDS */
    vx_VkFlags dst_stage = 0x00010000u;
    vx_VkMemoryBarrier mb = { VX_VK_STRUCTURE_TYPE_MEMORY_BARRIER, NULL, 0x00018000u, 0x00018000u };
    if (kind == 0) { /* ComputeToCompute */
        src_stage = 0x0800u; dst_stage = 0x0800u;
        mb.srcAccessMask = 0x40u; mb.dstAccessMask = 0x20u | 0x40u;
    } else if (kind == 1) { /* ComputeToRaster */
        src_stage = 0x0800u; dst_stage = 0x00008000u | 0x2u; /* ALL_GRAPHICS | DRAW_INDIRECT */
        mb.srcAccessMask = 0x40u; mb.dstAccessMask = 0x20u | 0x4u | 0x2u | 0x1u;
    } else if (kind == 2) { /* RasterToCompute */
        src_stage = 0x00008000u; dst_stage = 0x0800u;
        mb.srcAccessMask = 0x100u | 0x400u | 0x40u; mb.dstAccessMask = 0x20u;
    } else if (kind == 3) { /* TransferToShader */
        src_stage = 0x1000u; dst_stage = 0x00010000u;
        mb.srcAccessMask = 0x1000u; mb.dstAccessMask = 0x20u;
    } else if (kind == 4) { /* AccelBuildToTrace */
        src_stage = 0x02000000u; dst_stage = 0x02000000u | 0x0800u | 0x0080u;
        if (c->has_rt_pipeline) dst_stage |= 0x00200000u;
        mb.srcAccessMask = 0x00400000u; mb.dstAccessMask = 0x00200000u | 0x20u;
    }
    /* Ray tracing shaders count as "compute" for the coarse barriers. */
    if (c->has_rt_pipeline && kind < 4) {
        if (src_stage & 0x0800u) src_stage |= 0x00200000u;
        if (dst_stage & 0x0800u) dst_stage |= 0x00200000u;
    }
    c->vkCmdPipelineBarrier(L->cb, src_stage, dst_stage, 0, 1, &mb, 0, NULL, 0, NULL);
}

/* ----- Per-resource barriers (Vex `ResourceState` codes) ----- */

typedef struct vx_vk_tex_barrier_in {
    uint32_t handle, before, after, base_mip, mip_count, base_layer, layer_count;
} vx_vk_tex_barrier_in;

typedef struct vx_vk_buf_barrier_in {
    uint32_t handle, before, after;
    size_t offset, size;
} vx_vk_buf_barrier_in;

static inline uint32_t vx_vk_state_layout(uint32_t st, bool depth) {
    switch (st) {
        case 0: return VX_VK_IMAGE_LAYOUT_UNDEFINED;
        case 1: return VX_VK_IMAGE_LAYOUT_COLOR_ATTACH;
        case 2: return VX_VK_IMAGE_LAYOUT_DEPTH_ATTACH;
        case 3: return VX_VK_IMAGE_LAYOUT_DEPTH_READ_ONLY;
        case 4: return depth ? VX_VK_IMAGE_LAYOUT_DEPTH_READ_ONLY : VX_VK_IMAGE_LAYOUT_SHADER_READ;
        case 6: return VX_VK_IMAGE_LAYOUT_TRANSFER_SRC;
        case 7: return VX_VK_IMAGE_LAYOUT_TRANSFER_DST;
        case 8: return VX_VK_IMAGE_LAYOUT_PRESENT_SRC;
        default: return VX_VK_IMAGE_LAYOUT_GENERAL;
    }
}

static inline vx_VkFlags vx_vk_state_access(uint32_t st) {
    switch (st) {
        case 1: return 0x80u | 0x100u;          /* COLOR_ATTACHMENT_READ | WRITE */
        case 2: return 0x200u | 0x400u;         /* DEPTH_STENCIL_ATTACHMENT_READ | WRITE */
        case 3: return 0x200u | 0x20u;          /* DEPTH_STENCIL_ATTACHMENT_READ | SHADER_READ */
        case 4: return 0x20u | 0x8u;            /* SHADER_READ | UNIFORM_READ */
        case 5: return 0x20u | 0x40u;           /* SHADER_READ | SHADER_WRITE */
        case 6: return 0x800u;                  /* TRANSFER_READ */
        case 7: return 0x1000u;                 /* TRANSFER_WRITE */
        case 9: return 0x1u;                    /* INDIRECT_COMMAND_READ */
        case 10: return 0x4u;                   /* VERTEX_ATTRIBUTE_READ */
        case 11: return 0x2u;                   /* INDEX_READ */
        default: return 0u;
    }
}

static inline vx_VkFlags vx_vk_state_stages(const vx_vk_ctx* c, uint32_t st, bool src) {
    vx_VkFlags shaders = 0x8u | 0x80u | 0x800u; /* VERTEX | FRAGMENT | COMPUTE shader */
    if (c->has_rt_pipeline) shaders |= 0x00200000u;
    switch (st) {
        case 0: return src ? 0x1u : 0x1u;       /* TOP_OF_PIPE */
        case 1: return 0x400u;                  /* COLOR_ATTACHMENT_OUTPUT */
        case 2: return 0x100u | 0x200u;         /* EARLY | LATE_FRAGMENT_TESTS */
        case 3: return 0x100u | 0x200u | 0x80u;
        case 4: return shaders;
        case 5: return shaders;
        case 6: case 7: return 0x1000u;         /* TRANSFER */
        case 8: return src ? 0x400u : 0x2000u;  /* presented image: after color output / BOTTOM_OF_PIPE */
        case 9: return 0x2u;                    /* DRAW_INDIRECT */
        case 10: case 11: return 0x4u;          /* VERTEX_INPUT */
        default: return 0x00010000u;
    }
}

static inline void vx_vk_cmd_resource_barriers(vx_vk_ctx* c, uint32_t cmd,
                                               const vx_vk_tex_barrier_in* tb, size_t nt,
                                               const vx_vk_buf_barrier_in* bb, size_t nb) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L) return;
    vx_VkImageMemoryBarrier ib[32];
    vx_VkBufferMemoryBarrier bufb[32];
    size_t ti = 0, bi = 0;
    while (ti < nt || bi < nb) {
        uint32_t ni = 0, nbuf = 0;
        vx_VkFlags src_stage = 0, dst_stage = 0;
        for (; ti < nt && ni < 32; ti++) {
            const vx_vk_tex_barrier_in* in = &tb[ti];
            vx_VkImage img = 0;
            uint32_t aspect = 1u, mips = 1u, layers = 1u;
            bool depth = false;
            vx_vk_tex_slot* t = NULL;
            if ((in->handle & 0xFF000000u) == VX_VK_SWAPCHAIN_TEX_BASE) {
                uint32_t idx = in->handle & 0x00FFFFFFu;
                if (idx >= c->swap_img_count) continue;
                img = c->swap_images[idx];
            } else {
                t = vx_vk_tex(c, in->handle);
                if (!t) continue;
                img = t->img; aspect = t->aspect; mips = t->mips; layers = t->layers;
                depth = vx_vk_fmt_is_depth(t->fmt_enum);
            }
            uint32_t base_mip = in->base_mip < mips ? in->base_mip : mips - 1;
            uint32_t base_layer = in->base_layer < layers ? in->base_layer : layers - 1;
            uint32_t mip_n = in->mip_count ? in->mip_count : mips - base_mip;
            uint32_t layer_n = in->layer_count ? in->layer_count : layers - base_layer;
            bool full = t && base_mip == 0 && base_layer == 0 && mip_n >= mips && layer_n >= layers;
            uint32_t new_l = vx_vk_state_layout(in->after, depth);
            /* A storage texture is read in GENERAL, the layout its descriptors name. */
            bool general = t && t->rest == VX_VK_IMAGE_LAYOUT_GENERAL;
            if (general && new_l == VX_VK_IMAGE_LAYOUT_SHADER_READ) new_l = VX_VK_IMAGE_LAYOUT_GENERAL;
            /* The whole texture: trust the tracked layout (it also reflects automatic transitions). */
            uint32_t old_l = (full && in->before != 0) ? t->layout : vx_vk_state_layout(in->before, depth);
            if (general && old_l == VX_VK_IMAGE_LAYOUT_SHADER_READ) old_l = VX_VK_IMAGE_LAYOUT_GENERAL;
            vx_VkImageMemoryBarrier* b = &ib[ni++];
            memset(b, 0, sizeof(*b));
            b->sType = VX_VK_STRUCTURE_TYPE_IMAGE_MEM_BARRIER;
            b->srcAccessMask = vx_vk_state_access(in->before);
            b->dstAccessMask = vx_vk_state_access(in->after);
            b->oldLayout = old_l;
            b->newLayout = new_l;
            b->srcQueueFamilyIndex = 0xFFFFFFFFu;
            b->dstQueueFamilyIndex = 0xFFFFFFFFu;
            b->image = img;
            b->subresourceRange.aspectMask = aspect;
            b->subresourceRange.baseMipLevel = base_mip;
            b->subresourceRange.levelCount = mip_n;
            b->subresourceRange.baseArrayLayer = base_layer;
            b->subresourceRange.layerCount = layer_n;
            src_stage |= vx_vk_state_stages(c, in->before, true);
            dst_stage |= vx_vk_state_stages(c, in->after, false);
            if (full) t->layout = new_l;
        }
        for (; bi < nb && nbuf < 32; bi++) {
            const vx_vk_buf_barrier_in* in = &bb[bi];
            vx_vk_buf_slot* bs = vx_vk_buf(c, in->handle);
            if (!bs) continue;
            vx_VkBufferMemoryBarrier* b = &bufb[nbuf++];
            memset(b, 0, sizeof(*b));
            b->sType = VX_VK_STRUCTURE_TYPE_BUFFER_MEM_BARRIER;
            b->srcAccessMask = vx_vk_state_access(in->before);
            b->dstAccessMask = vx_vk_state_access(in->after);
            b->srcQueueFamilyIndex = 0xFFFFFFFFu;
            b->dstQueueFamilyIndex = 0xFFFFFFFFu;
            b->buffer = bs->buf;
            b->offset = (vx_VkDeviceSize)in->offset;
            b->size = in->size ? (vx_VkDeviceSize)in->size : 0xFFFFFFFFFFFFFFFFULL; /* VK_WHOLE_SIZE */
            src_stage |= vx_vk_state_stages(c, in->before, true);
            dst_stage |= vx_vk_state_stages(c, in->after, false);
        }
        if (ni == 0 && nbuf == 0) continue;
        c->vkCmdPipelineBarrier(L->cb, src_stage, dst_stage, 0, 0, NULL, nbuf, nbuf ? bufb : NULL, ni, ni ? ib : NULL);
    }
}

static inline void vx_vk_cmd_set_stencil_reference(vx_vk_ctx* c, uint32_t cmd, uint32_t ref) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (L) c->vkCmdSetStencilReference(L->cb, 3u /* FRONT_AND_BACK */, ref);
}

/* ----- Indirect draws & dispatch ----- */

static inline void vx_vk_cmd_draw_indirect(vx_vk_ctx* c, uint32_t cmd, bool indexed, uint32_t args, size_t offset,
                                           uint32_t draw_count, uint32_t stride, uint32_t count_buf, size_t count_offset) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_buf_slot* ab = vx_vk_buf(c, args);
    if (!L || !ab || draw_count == 0) return;
    if (count_buf != 0) {
        vx_vk_buf_slot* cb = vx_vk_buf(c, count_buf);
        if (!cb || !c->has_indirect_count) return;
        if (indexed) c->vkCmdDrawIndexedIndirectCount(L->cb, ab->buf, offset, cb->buf, count_offset, draw_count, stride);
        else c->vkCmdDrawIndirectCount(L->cb, ab->buf, offset, cb->buf, count_offset, draw_count, stride);
        return;
    }
    if (draw_count > 1 && !c->has_multi_draw_indirect) {
        /* Without multiDrawIndirect: one indirect draw per record (same result, more commands). */
        for (uint32_t i = 0; i < draw_count; i++) {
            vx_VkDeviceSize off = (vx_VkDeviceSize)offset + (vx_VkDeviceSize)i * stride;
            if (indexed) c->vkCmdDrawIndexedIndirect(L->cb, ab->buf, off, 1, stride);
            else c->vkCmdDrawIndirect(L->cb, ab->buf, off, 1, stride);
        }
        return;
    }
    if (indexed) c->vkCmdDrawIndexedIndirect(L->cb, ab->buf, offset, draw_count, stride);
    else c->vkCmdDrawIndirect(L->cb, ab->buf, offset, draw_count, stride);
}

static inline void vx_vk_cmd_dispatch_indirect(vx_vk_ctx* c, uint32_t cmd, uint32_t args, size_t offset) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_buf_slot* ab = vx_vk_buf(c, args);
    if (L && ab) c->vkCmdDispatchIndirect(L->cb, ab->buf, offset);
}

/* ----- Texture copies, blits & mips ----- */

typedef struct vx_vk_region_in {
    uint32_t mip, base_layer, layer_count, x, y, z, width, height, depth;
} vx_vk_region_in;

/* Resolves a region against texture `t`: defaults (0 = rest of the mip) and subresource layers. */
static inline bool vx_vk_resolve_region(const vx_vk_tex_slot* t, const vx_vk_region_in* r, uint32_t aspect,
                                        vx_VkImageSubresourceLayers* sub, vx_VkOffset3D* off, vx_VkExtent3D* ext) {
    if (r->mip >= t->mips) return false;
    uint32_t mw = vx_vk_mip_dim(t->width, r->mip);
    uint32_t mh = vx_vk_mip_dim(t->height, r->mip);
    uint32_t md = vx_vk_mip_dim(t->depth, r->mip);
    if (r->x >= mw || r->y >= mh || r->z >= md) return false;
    uint32_t layers = r->layer_count ? r->layer_count : 1u;
    if (r->base_layer + layers > t->layers) return false;
    sub->aspectMask = aspect;
    sub->mipLevel = r->mip;
    sub->baseArrayLayer = r->base_layer;
    sub->layerCount = layers;
    off->x = (int32_t)r->x; off->y = (int32_t)r->y; off->z = (int32_t)r->z;
    ext->width = r->width ? r->width : mw - r->x;
    ext->height = r->height ? r->height : mh - r->y;
    ext->depth = r->depth ? r->depth : md - r->z;
    return r->x + ext->width <= mw && r->y + ext->height <= mh && r->z + ext->depth <= md;
}

static inline void vx_vk_cmd_copy_buffer_to_texture(vx_vk_ctx* c, uint32_t cmd, uint32_t buf, size_t offset,
                                                    uint32_t bytes_per_row, uint32_t rows_per_image,
                                                    uint32_t tex, const vx_vk_region_in* r) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_buf_slot* bs = vx_vk_buf(c, buf);
    vx_vk_tex_slot* t = vx_vk_tex(c, tex);
    if (!L || !bs || !t || !r || t->samples > 1) return;
    vx_VkBufferImageCopy region = {0};
    if (!vx_vk_resolve_region(t, r, (t->aspect & 2u) ? 2u : t->aspect, &region.imageSubresource, &region.imageOffset, &region.imageExtent)) return;
    region.bufferOffset = offset;
    region.bufferRowLength = bytes_per_row ? (bytes_per_row / t->bpp) * t->block : 0u;
    region.bufferImageHeight = rows_per_image ? rows_per_image * t->block : 0u;
    vx_vk_transition_image(c, L->cb, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_DST);
    c->vkCmdCopyBufferToImage(L->cb, bs->buf, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, 1, &region);
    vx_vk_transition_image(c, L->cb, t->img, t->aspect, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, t->rest);
    t->layout = t->rest;
}

static inline void vx_vk_cmd_copy_texture_to_buffer(vx_vk_ctx* c, uint32_t cmd, uint32_t tex, const vx_vk_region_in* r,
                                                    uint32_t buf, size_t offset, uint32_t bytes_per_row, uint32_t rows_per_image) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_buf_slot* bs = vx_vk_buf(c, buf);
    vx_vk_tex_slot* t = vx_vk_tex(c, tex);
    if (!L || !bs || !t || !r || t->samples > 1) return;
    vx_VkBufferImageCopy region = {0};
    if (!vx_vk_resolve_region(t, r, (t->aspect & 2u) ? 2u : t->aspect, &region.imageSubresource, &region.imageOffset, &region.imageExtent)) return;
    region.bufferOffset = offset;
    region.bufferRowLength = bytes_per_row ? (bytes_per_row / t->bpp) * t->block : 0u;
    region.bufferImageHeight = rows_per_image ? rows_per_image * t->block : 0u;
    vx_vk_transition_image(c, L->cb, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC);
    c->vkCmdCopyImageToBuffer(L->cb, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, bs->buf, 1, &region);
    vx_vk_transition_image(c, L->cb, t->img, t->aspect, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, t->rest);
    t->layout = t->rest;
}

/* Moves src and dst into transfer layouts (GENERAL when they are the same image). */
static inline void vx_vk_xfer_pair_begin(vx_vk_ctx* c, vx_VkCommandBuffer cb, vx_vk_tex_slot* s, vx_vk_tex_slot* d, uint32_t* sl, uint32_t* dl) {
    if (s == d) {
        vx_vk_transition_image(c, cb, s->img, s->aspect, s->layout, VX_VK_IMAGE_LAYOUT_GENERAL);
        *sl = *dl = VX_VK_IMAGE_LAYOUT_GENERAL;
        return;
    }
    vx_vk_transition_image(c, cb, s->img, s->aspect, s->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC);
    vx_vk_transition_image(c, cb, d->img, d->aspect, d->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_DST);
    *sl = VX_VK_IMAGE_LAYOUT_TRANSFER_SRC;
    *dl = VX_VK_IMAGE_LAYOUT_TRANSFER_DST;
}

static inline void vx_vk_xfer_pair_end(vx_vk_ctx* c, vx_VkCommandBuffer cb, vx_vk_tex_slot* s, vx_vk_tex_slot* d, uint32_t sl, uint32_t dl) {
    vx_vk_transition_image(c, cb, s->img, s->aspect, sl, s->rest);
    s->layout = s->rest;
    if (d != s) {
        vx_vk_transition_image(c, cb, d->img, d->aspect, dl, d->rest);
        d->layout = d->rest;
    }
}

static inline void vx_vk_cmd_copy_texture(vx_vk_ctx* c, uint32_t cmd, uint32_t src, const vx_vk_region_in* sr,
                                          uint32_t dst, const vx_vk_region_in* dr) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_tex_slot* s = vx_vk_tex(c, src);
    vx_vk_tex_slot* d = vx_vk_tex(c, dst);
    if (!L || !s || !d || !sr || !dr || s->samples != d->samples) return;
    vx_VkImageCopy ic = {0};
    vx_VkExtent3D dext;
    if (!vx_vk_resolve_region(s, sr, s->aspect, &ic.srcSubresource, &ic.srcOffset, &ic.extent)) return;
    vx_vk_region_in dr2 = *dr;
    dr2.width = ic.extent.width; dr2.height = ic.extent.height; dr2.depth = ic.extent.depth;
    dr2.layer_count = ic.srcSubresource.layerCount;
    if (!vx_vk_resolve_region(d, &dr2, d->aspect, &ic.dstSubresource, &ic.dstOffset, &dext)) return;
    uint32_t sl, dl;
    vx_vk_xfer_pair_begin(c, L->cb, s, d, &sl, &dl);
    c->vkCmdCopyImage(L->cb, s->img, sl, d->img, dl, 1, &ic);
    vx_vk_xfer_pair_end(c, L->cb, s, d, sl, dl);
}

static inline void vx_vk_cmd_blit_texture(vx_vk_ctx* c, uint32_t cmd, uint32_t src, const vx_vk_region_in* sr,
                                          uint32_t dst, const vx_vk_region_in* dr, uint32_t filter) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_tex_slot* s = vx_vk_tex(c, src);
    vx_vk_tex_slot* d = vx_vk_tex(c, dst);
    if (!L || !s || !d || !sr || !dr || s->samples > 1 || d->samples > 1 || s->block > 1 || d->block > 1) return;
    vx_VkImageBlit ib = {0};
    vx_VkOffset3D so, dof;
    vx_VkExtent3D se, de;
    if (!vx_vk_resolve_region(s, sr, s->aspect, &ib.srcSubresource, &so, &se)) return;
    if (!vx_vk_resolve_region(d, dr, d->aspect, &ib.dstSubresource, &dof, &de)) return;
    ib.srcOffsets[0] = so;
    ib.srcOffsets[1] = (vx_VkOffset3D){ so.x + (int32_t)se.width, so.y + (int32_t)se.height, so.z + (int32_t)se.depth };
    ib.dstOffsets[0] = dof;
    ib.dstOffsets[1] = (vx_VkOffset3D){ dof.x + (int32_t)de.width, dof.y + (int32_t)de.height, dof.z + (int32_t)de.depth };
    uint32_t sl, dl;
    vx_vk_xfer_pair_begin(c, L->cb, s, d, &sl, &dl);
    bool depth = vx_vk_fmt_is_depth(s->fmt_enum);
    c->vkCmdBlitImage(L->cb, s->img, sl, d->img, dl, 1, &ib, (filter == 0 && !depth) ? 1u /* LINEAR */ : 0u /* NEAREST */);
    vx_vk_xfer_pair_end(c, L->cb, s, d, sl, dl);
}

/* One barrier on a mip range of `t` (every layer). */
static inline void vx_vk_mip_barrier(vx_vk_ctx* c, vx_VkCommandBuffer cb, vx_vk_tex_slot* t, uint32_t mip, uint32_t count,
                                     uint32_t old_l, uint32_t new_l, vx_VkFlags src_access, vx_VkFlags dst_access, vx_VkFlags dst_stage) {
    vx_VkImageMemoryBarrier b = {0};
    b.sType = VX_VK_STRUCTURE_TYPE_IMAGE_MEM_BARRIER;
    b.srcAccessMask = src_access;
    b.dstAccessMask = dst_access;
    b.oldLayout = old_l;
    b.newLayout = new_l;
    b.srcQueueFamilyIndex = 0xFFFFFFFFu;
    b.dstQueueFamilyIndex = 0xFFFFFFFFu;
    b.image = t->img;
    b.subresourceRange.aspectMask = t->aspect;
    b.subresourceRange.baseMipLevel = mip;
    b.subresourceRange.levelCount = count;
    b.subresourceRange.layerCount = t->layers;
    c->vkCmdPipelineBarrier(cb, 0x1000u /* TRANSFER */, dst_stage, 0, 0, NULL, 0, NULL, 1, &b);
}

static inline void vx_vk_cmd_generate_mipmaps(vx_vk_ctx* c, uint32_t cmd, uint32_t tex) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_tex_slot* t = vx_vk_tex(c, tex);
    if (!L || !t || t->mips < 2 || t->block > 1 || vx_vk_fmt_is_depth(t->fmt_enum) || t->samples > 1) return;
    vx_vk_transition_image(c, L->cb, t->img, t->aspect, t->layout, VX_VK_IMAGE_LAYOUT_TRANSFER_DST);
    for (uint32_t m = 1; m < t->mips; m++) {
        /* Level m-1 was written (upload or previous blit): make it the blit source. */
        vx_vk_mip_barrier(c, L->cb, t, m - 1, 1, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, 0x1000u, 0x800u, 0x1000u);
        vx_VkImageBlit ib = {0};
        ib.srcSubresource = (vx_VkImageSubresourceLayers){ t->aspect, m - 1, 0, t->layers };
        ib.srcOffsets[1] = (vx_VkOffset3D){ (int32_t)vx_vk_mip_dim(t->width, m - 1), (int32_t)vx_vk_mip_dim(t->height, m - 1), (int32_t)vx_vk_mip_dim(t->depth, m - 1) };
        ib.dstSubresource = (vx_VkImageSubresourceLayers){ t->aspect, m, 0, t->layers };
        ib.dstOffsets[1] = (vx_VkOffset3D){ (int32_t)vx_vk_mip_dim(t->width, m), (int32_t)vx_vk_mip_dim(t->height, m), (int32_t)vx_vk_mip_dim(t->depth, m) };
        c->vkCmdBlitImage(L->cb, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, t->img, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, 1, &ib, 1u /* LINEAR */);
    }
    /* Levels 0..n-2 are TRANSFER_SRC, the last one TRANSFER_DST: everything back to SHADER_READ. */
    vx_vk_mip_barrier(c, L->cb, t, 0, t->mips - 1, VX_VK_IMAGE_LAYOUT_TRANSFER_SRC, t->rest, 0x800u, 0x20u, 0x00010000u);
    vx_vk_mip_barrier(c, L->cb, t, t->mips - 1, 1, VX_VK_IMAGE_LAYOUT_TRANSFER_DST, t->rest, 0x1000u, 0x20u, 0x00010000u);
    t->layout = t->rest;
}

/* ----- Timestamp queries ----- */

static inline vx_vk_query_slot* vx_vk_qs(vx_vk_ctx* c, uint32_t handle) {
    if (!c || handle == 0) return NULL;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot >= VX_VK_MAX_QUERY_SETS || !c->query_sets[slot].alive) return NULL;
    return &c->query_sets[slot];
}

static inline uint32_t vx_vk_create_query_set(vx_vk_ctx* c, uint32_t count) {
    if (!c || !c->has_timestamps || count == 0) return 0;
    for (uint32_t i = 0; i < VX_VK_MAX_QUERY_SETS; i++) {
        if (c->query_sets[i].alive) continue;
        vx_VkQueryPoolCreateInfo qci = {0};
        qci.sType = VX_VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
        qci.queryType = 2u; /* TIMESTAMP */
        qci.queryCount = count;
        if (c->vkCreateQueryPool(c->device, &qci, NULL, &c->query_sets[i].pool) != VX_VK_SUCCESS) return 0;
        /* Queries start unavailable; reset once so the first frame can write them directly. */
        vx_vk_one_shot_begin(c);
        c->vkCmdResetQueryPool(c->xfer_cmd, c->query_sets[i].pool, 0, count);
        vx_vk_one_shot_end(c);
        c->query_sets[i].alive = true;
        c->query_sets[i].count = count;
        return vx_vk_pack(i + 1, 1);
    }
    return 0;
}

static inline void vx_vk_destroy_query_set(vx_vk_ctx* c, uint32_t handle) {
    vx_vk_query_slot* q = vx_vk_qs(c, handle);
    if (!q) return;
    c->vkDeviceWaitIdle(c->device);
    c->vkDestroyQueryPool(c->device, q->pool, NULL);
    q->alive = false;
}

/* Returns 0 = ok, 1 = not available yet, 2 = invalid. Values are converted to nanoseconds. */
static inline uint32_t vx_vk_read_query_results(vx_vk_ctx* c, uint32_t handle, uint32_t first, uint32_t count, uint64_t* out) {
    vx_vk_query_slot* q = vx_vk_qs(c, handle);
    if (!q || !out || count == 0 || first + count > q->count) return 2;
    uint64_t pairs[2 * 64];
    for (uint32_t done = 0; done < count; ) {
        uint32_t n = count - done < 64 ? count - done : 64;
        vx_VkResult r = c->vkGetQueryPoolResults(c->device, q->pool, first + done, n, sizeof(pairs), pairs, 16,
                                                 0x1u | 0x4u /* 64_BIT | WITH_AVAILABILITY */);
        if (r != VX_VK_SUCCESS && r != 1 /* VK_NOT_READY */) return 2;
        for (uint32_t i = 0; i < n; i++) {
            if (pairs[2 * i + 1] == 0) return 1;
            out[done + i] = (uint64_t)((double)pairs[2 * i] * (double)c->timestamp_period);
        }
        done += n;
    }
    return 0;
}

static inline void vx_vk_cmd_reset_queries(vx_vk_ctx* c, uint32_t cmd, uint32_t handle, uint32_t first, uint32_t count) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_query_slot* q = vx_vk_qs(c, handle);
    if (!L || !q || first >= q->count) return;
    if (count == 0 || first + count > q->count) count = q->count - first;
    c->vkCmdResetQueryPool(L->cb, q->pool, first, count);
}

static inline void vx_vk_cmd_write_timestamp(vx_vk_ctx* c, uint32_t cmd, uint32_t handle, uint32_t index) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    vx_vk_query_slot* q = vx_vk_qs(c, handle);
    if (!L || !q || index >= q->count) return;
    c->vkCmdWriteTimestamp(L->cb, 0x2000u /* BOTTOM_OF_PIPE */, q->pool, index);
}

/* ----- Debug labels (VK_EXT_debug_utils) ----- */

static inline void vx_vk_label(vx_VkDebugUtilsLabelEXT* l, char* buf, size_t cap, const char* label, size_t len) {
    size_t n = len < cap - 1 ? len : cap - 1;
    if (n > 0 && label) memcpy(buf, label, n);
    buf[n] = '\0';
    memset(l, 0, sizeof(*l));
    l->sType = VX_VK_STRUCTURE_TYPE_DEBUG_UTILS_LABEL;
    l->pLabelName = buf;
}

static inline void vx_vk_cmd_push_debug_group(vx_vk_ctx* c, uint32_t cmd, const char* label, size_t len) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L || !c->has_debug_utils) return;
    char buf[256];
    vx_VkDebugUtilsLabelEXT l;
    vx_vk_label(&l, buf, sizeof(buf), label, len);
    c->vkCmdBeginDebugUtilsLabelEXT(L->cb, &l);
}

static inline void vx_vk_cmd_pop_debug_group(vx_vk_ctx* c, uint32_t cmd) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (L && c->has_debug_utils) c->vkCmdEndDebugUtilsLabelEXT(L->cb);
}

static inline void vx_vk_cmd_insert_debug_marker(vx_vk_ctx* c, uint32_t cmd, const char* label, size_t len) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!L || !c->has_debug_utils) return;
    char buf[256];
    vx_VkDebugUtilsLabelEXT l;
    vx_vk_label(&l, buf, sizeof(buf), label, len);
    c->vkCmdInsertDebugUtilsLabelEXT(L->cb, &l);
}


static inline void vx_vk_cmd_set_viewport(vx_vk_ctx* c, uint32_t cmd, float x, float y, float w, float h, float min_d, float max_d) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L) return;
    vx_VkViewport vp = { x, y + h, w, -h, min_d, max_d };
    c->vkCmdSetViewport(L->cb, 0, 1, &vp);
}

static inline void vx_vk_cmd_set_scissor(vx_vk_ctx* c, uint32_t cmd, int32_t x, int32_t y, uint32_t w, uint32_t h) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L) return;
    vx_VkRect2D sc = { {x, y}, {w, h} };
    c->vkCmdSetScissor(L->cb, 0, 1, &sc);
}

static inline void vx_vk_cmd_bind_raster(vx_vk_ctx* c, uint32_t cmd, uint32_t handle) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        c->vkCmdBindPipeline(L->cb, 0u /* GRAPHICS */, c->pipes[slot].pipe);
        if (c->bindless_set) {
            c->vkCmdBindDescriptorSets(L->cb, 0u, c->global_layout, 0, 1, &c->bindless_set, 0, NULL);
        }
    }
}

static inline void vx_vk_cmd_bind_compute(vx_vk_ctx* c, uint32_t cmd, uint32_t handle) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive) {
        c->vkCmdBindPipeline(L->cb, 1u /* COMPUTE */, c->pipes[slot].pipe);
        if (c->bindless_set) {
            c->vkCmdBindDescriptorSets(L->cb, 1u, c->global_layout, 0, 1, &c->bindless_set, 0, NULL);
        }
    }
}

static inline void vx_vk_cmd_bind_rt(vx_vk_ctx* c, uint32_t cmd, uint32_t handle) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->pipe_count && c->pipes[slot].alive && c->pipes[slot].kind == 2) {
        c->vkCmdBindPipeline(L->cb, 1000165000u /* RAY_TRACING_KHR */, c->pipes[slot].pipe);
        if (c->bindless_set) {
            c->vkCmdBindDescriptorSets(L->cb, 1000165000u, c->global_layout, 0, 1, &c->bindless_set, 0, NULL);
        }
        L->bound_rt_pipe = handle;
    }
}

static inline void vx_vk_cmd_push_constants(vx_vk_ctx* c, uint32_t cmd, const void* data, size_t len) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || !data || len == 0) return;
    uint32_t sz = (uint32_t)(len <= 128 ? len : 128);
    c->vkCmdPushConstants(L->cb, c->global_layout, VX_VK_SHADER_STAGE_ALL, 0, sz, data);
}

static inline void vx_vk_cmd_bind_vertex_buffer(vx_vk_ctx* c, uint32_t cmd, uint32_t slot_idx, uint32_t handle, size_t offset) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        vx_VkDeviceSize off = (vx_VkDeviceSize)offset;
        c->vkCmdBindVertexBuffers(L->cb, slot_idx, 1, &c->buffers[slot].buf, &off);
    }
}

static inline void vx_vk_cmd_bind_index_buffer(vx_vk_ctx* c, uint32_t cmd, uint32_t handle, size_t offset, uint32_t is_u16) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || handle == 0) return;
    uint32_t slot = (handle & 0x00FFFFFFu) - 1;
    if (slot < c->buf_count && c->buffers[slot].alive) {
        c->vkCmdBindIndexBuffer(L->cb, c->buffers[slot].buf, (vx_VkDeviceSize)offset, is_u16 ? 0u : 1u);
    }
}

static inline void vx_vk_cmd_draw(vx_vk_ctx* c, uint32_t cmd, uint32_t vc, uint32_t ic, uint32_t fv, uint32_t fi) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (c && L) c->vkCmdDraw(L->cb, vc, ic, fv, fi);
}

static inline void vx_vk_cmd_draw_indexed(vx_vk_ctx* c, uint32_t cmd, uint32_t ic, uint32_t inst, uint32_t fi, int32_t vo, uint32_t finst) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (c && L) c->vkCmdDrawIndexed(L->cb, ic, inst, fi, vo, finst);
}

static inline void vx_vk_cmd_dispatch(vx_vk_ctx* c, uint32_t cmd, uint32_t gx, uint32_t gy, uint32_t gz) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (c && L) c->vkCmdDispatch(L->cb, gx, gy, gz);
}

static inline void vx_vk_cmd_build_blas(vx_vk_ctx* c, uint32_t cmd, uint32_t blas_handle) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || !c->vkCmdBuildAccelerationStructuresKHR || blas_handle == 0) return;
    uint32_t slot = (blas_handle & 0x00FFFFFFu) - 1;
    if (slot >= c->blas_count || !c->blases[slot].alive) return;
    vx_vk_blas_slot* b = &c->blases[slot];
    uint32_t vs = (b->vert_buf_handle & 0x00FFFFFFu) - 1;
    if (vs >= c->buf_count || !c->buffers[vs].alive) return;

    vx_VkBufferDeviceAddressInfo sai = { VX_VK_STRUCTURE_TYPE_BUF_DEV_ADDR_INFO, NULL, b->scratch_buf };
    vx_VkDeviceAddress scr_addr = c->vkGetBufferDeviceAddress(c->device, &sai);

    vx_VkAccelerationStructureGeometryKHR geom = {0};
    geom.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM;
    geom.geometryType = 0u;
    geom.flags = b->opaque ? 1u : 0u;
    geom.geometry.triangles.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_TRIANGLES_DATA;
    geom.geometry.triangles.vertexFormat = VX_VK_FORMAT_R32G32B32_SFLOAT;
    geom.geometry.triangles.vertexData.deviceAddress = c->buffers[vs].dev_addr;
    geom.geometry.triangles.vertexStride = b->vert_stride;
    geom.geometry.triangles.maxVertex = b->vert_count > 0 ? b->vert_count - 1u : 0u;
    geom.geometry.triangles.indexType = (b->idx_buf_handle != 0 && b->idx_count > 0) ? 1u : 1000165000u;
    if (b->idx_buf_handle != 0 && b->idx_count > 0) {
        uint32_t is = (b->idx_buf_handle & 0x00FFFFFFu) - 1;
        if (is < c->buf_count && c->buffers[is].alive) {
            geom.geometry.triangles.indexData.deviceAddress = c->buffers[is].dev_addr;
        }
    }

    vx_VkAccelerationStructureBuildGeometryInfoKHR bgi = {0};
    bgi.sType = VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_GEOM_INFO;
    bgi.type = 1u;
    bgi.flags = 0x4u;
    bgi.mode = 0u; /* BUILD */
    bgi.dstAccelerationStructure = b->accel;
    bgi.geometryCount = 1;
    bgi.pGeometries = &geom;
    bgi.scratchData.deviceAddress = scr_addr;

    vx_VkAccelerationStructureBuildRangeInfoKHR range = {0};
    range.primitiveCount = (b->idx_buf_handle != 0 && b->idx_count > 0) ? (b->idx_count / 3u) : (b->vert_count / 3u);
    if (range.primitiveCount == 0) range.primitiveCount = 1;
    const vx_VkAccelerationStructureBuildRangeInfoKHR* prange = &range;
    c->vkCmdBuildAccelerationStructuresKHR(L->cb, 1, &bgi, &prange);
}

static inline void vx_vk_cmd_build_tlas(vx_vk_ctx* c, uint32_t cmd, uint32_t tlas_handle, const vx_vk_rt_inst_in* insts, size_t count) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || !c->vkCmdBuildAccelerationStructuresKHR || tlas_handle == 0) return;
    uint32_t slot = (tlas_handle & 0x00FFFFFFu) - 1;
    if (slot >= c->tlas_count || !c->tlases[slot].alive) return;
    vx_vk_tlas_slot* t = &c->tlases[slot];
    uint32_t n = (uint32_t)(count < t->max_instances ? count : t->max_instances);

    if (n > 0 && insts) {
        void* mapped = NULL;
        c->vkMapMemory(c->device, t->inst_mem, 0, (vx_VkDeviceSize)(n * sizeof(vx_VkAccelerationStructureInstanceKHR)), 0, &mapped);
        vx_VkAccelerationStructureInstanceKHR* dst = (vx_VkAccelerationStructureInstanceKHR*)mapped;
        for (uint32_t i = 0; i < n; i++) {
            memcpy(dst[i].transform, insts[i].transform, 12 * sizeof(float));
            dst[i].custom_and_mask = (insts[i].custom_index & 0x00FFFFFFu) | ((uint32_t)insts[i].mask << 24);
            dst[i].sbt_and_flags = (insts[i].sbt_offset & 0x00FFFFFFu);
            uint32_t bs = (insts[i].blas_handle & 0x00FFFFFFu) - 1;
            dst[i].accelerationStructureReference = (bs < c->blas_count && c->blases[bs].alive) ? c->blases[bs].dev_addr : 0;
        }
        c->vkUnmapMemory(c->device, t->inst_mem);
    }

    vx_VkBufferDeviceAddressInfo sai = { VX_VK_STRUCTURE_TYPE_BUF_DEV_ADDR_INFO, NULL, t->scratch_buf };
    vx_VkDeviceAddress scr_addr = c->vkGetBufferDeviceAddress(c->device, &sai);

    vx_VkAccelerationStructureGeometryKHR geom = {0};
    geom.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM;
    geom.geometryType = 2u; /* INSTANCES */
    geom.geometry.instances.sType = VX_VK_STRUCTURE_TYPE_ACCEL_GEOM_INSTANCES_DATA;
    geom.geometry.instances.data.deviceAddress = t->inst_addr;

    vx_VkAccelerationStructureBuildGeometryInfoKHR bgi = {0};
    bgi.sType = VX_VK_STRUCTURE_TYPE_ACCEL_BUILD_GEOM_INFO;
    bgi.type = 0u; /* TOP_LEVEL */
    bgi.flags = 0x4u;
    bgi.mode = 0u;
    bgi.dstAccelerationStructure = t->accel;
    bgi.geometryCount = 1;
    bgi.pGeometries = &geom;
    bgi.scratchData.deviceAddress = scr_addr;

    vx_VkAccelerationStructureBuildRangeInfoKHR range = { n, 0, 0, 0 };
    const vx_VkAccelerationStructureBuildRangeInfoKHR* prange = &range;
    c->vkCmdBuildAccelerationStructuresKHR(L->cb, 1, &bgi, &prange);
}

static inline void vx_vk_cmd_trace_rays(vx_vk_ctx* c, uint32_t cmd, uint32_t w, uint32_t h, uint32_t d) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || !c->vkCmdTraceRaysKHR || L->bound_rt_pipe == 0) return;
    uint32_t slot = (L->bound_rt_pipe & 0x00FFFFFFu) - 1;
    if (slot >= c->pipe_count || !c->pipes[slot].alive || c->pipes[slot].kind != 2) return;
    vx_vk_pipe_slot* ps = &c->pipes[slot];
    c->vkCmdTraceRaysKHR(L->cb, &ps->rgen_region, &ps->miss_region, &ps->hit_region, &ps->call_region, w, h, d);
}

static inline void vx_vk_cmd_copy_buffer(vx_vk_ctx* c, uint32_t cmd, uint32_t src, size_t src_off, uint32_t dst, size_t dst_off, size_t size) {
    vx_vk_cmdlist* L = vx_vk_list(c, cmd);
    if (!c || !L || src == 0 || dst == 0 || size == 0) return;
    uint32_t ss = (src & 0x00FFFFFFu) - 1;
    uint32_t ds = (dst & 0x00FFFFFFu) - 1;
    if (ss >= c->buf_count || ds >= c->buf_count) return;
    if (!c->buffers[ss].alive || !c->buffers[ds].alive) return;
    vx_VkBufferCopy region = { (vx_VkDeviceSize)src_off, (vx_VkDeviceSize)dst_off, (vx_VkDeviceSize)size };
    c->vkCmdCopyBuffer(L->cb, c->buffers[ss].buf, c->buffers[ds].buf, 1, &region);
}

/* Submits the lists as one batch; returns its submission value (0 on failure). */
static inline uint64_t vx_vk_cmd_submit(vx_vk_ctx* c, const uint32_t* cmds, size_t n, bool wait) {
    if (!c || !cmds || n == 0 || n > VX_VK_MAX_LISTS) return 0;
    vx_VkCommandBuffer cbs[VX_VK_MAX_LISTS];
    vx_vk_cmdlist* lists[VX_VK_MAX_LISTS];
    bool uses_swap = false;
    for (size_t i = 0; i < n; i++) {
        lists[i] = vx_vk_list(c, cmds[i]);
        if (!lists[i]) return 0;
        for (size_t j = 0; j < i; j++) if (lists[j] == lists[i]) return 0;
    }
    for (size_t i = 0; i < n; i++) {
        c->vkEndCommandBuffer(lists[i]->cb);
        cbs[i] = lists[i]->cb;
        uses_swap = uses_swap || lists[i]->uses_swap;
    }
    uint64_t v = vx_vk_submit_raw(c, cbs, (uint32_t)n, uses_swap);
    for (size_t i = 0; i < n; i++) {
        lists[i]->state = v ? 2u : 0u;
        lists[i]->value = v;
    }
    if (v && wait) (void)vx_vk_wait_value(c, v, 0xFFFFFFFFFFFFFFFFULL);
    return v;
}


#endif /* VX_VULKAN_H */
