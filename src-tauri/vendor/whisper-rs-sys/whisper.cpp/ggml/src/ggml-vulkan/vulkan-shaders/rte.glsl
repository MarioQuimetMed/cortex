// Cambio de Cortex: sin esta guarda el archivo se incluye dos veces y el SDK de Vulkan 1.4.370 lo rechaza.
#ifndef RTE_GLSL
#define RTE_GLSL
#if RTE16
#extension GL_EXT_spirv_intrinsics : enable
spirv_execution_mode(capabilities = [4467], 4462, 16); // RoundingModeRTE, 16 bits
#endif // RTE16
#endif // RTE_GLSL
