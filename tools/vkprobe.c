/* vkprobe —— WinShell 图形诊断探针（NDK / aarch64）
 *
 * 以 dlopen("libvulkan.so") 方式枚举 Android Vulkan loader 实际暴露的设备与扩展，
 * 用于 `gpu probe` 命令：确认设备驱动（Qualcomm 官方 / Turnip 等）、Vulkan 版本、
 * 以及 DXVK / vkd3d-proton 关心的扩展是否齐全。
 * 不依赖链接 libvulkan.so，Android 7（Vulkan 1.0 loader）也能运行。
 */
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <vulkan/vulkan.h>

static const char *driver_id_name(uint32_t id) {
    switch (id) {
        case 0: return "AMD_PROPRIETARY";
        case 1: return "AMD_OPEN_SOURCE";
        case 2: return "MESA_RADV";
        case 3: return "NVIDIA_PROPRIETARY";
        case 4: return "INTEL_PROPRIETARY_WINDOWS";
        case 5: return "INTEL_OPEN_SOURCE_MESA";
        case 6: return "IMAGINATION_PROPRIETARY";
        case 7: return "QUALCOMM_PROPRIETARY";
        case 8: return "ARM_PROPRIETARY";
        case 9: return "GOOGLE_SWIFTSHADER";
        case 10: return "GGP_PROPRIETARY";
        case 11: return "BROADCOM_PROPRIETARY";
        case 12: return "MESA_LLVMPIPE";
        case 13: return "MOLTENVK";
        case 14: return "COREAVI_PROPRIETARY";
        case 15: return "JUICE_PROPRIETARY";
        case 16: return "VERISILICON_PROPRIETARY";
        case 17: return "MESA_TURNIP";
        case 18: return "MESA_V3DV";
        case 19: return "MESA_PANVK";
        case 20: return "SAMSUNG_PROPRIETARY";
        case 21: return "MESA_VENUS";
        case 22: return "MESA_DOZEN";
        case 23: return "MESA_NVK";
        case 24: return "IMAGINATION_OPEN_SOURCE_MESA";
        case 25: return "MESA_HONEYKRISP";
        case 0x80000001u: return "QUALCOMM_PROPRIETARY(android)";
        case 0x80000002u: return "ARM_PROPRIETARY(android)";
        case 0x80000003u: return "IMAGINATION(android)";
        case 0x80000004u: return "MESA_TURNIP(android)";
        default: return "未知 driverID";
    }
}

static void vkver(uint32_t v, char *buf, size_t n) {
    snprintf(buf, n, "%u.%u.%u", VK_VERSION_MAJOR(v), VK_VERSION_MINOR(v), VK_VERSION_PATCH(v));
}

int main(int argc, char **argv) {
    int verbose = (argc > 1 && strcmp(argv[1], "-v") == 0);
    void *lib = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
    if (!lib) lib = dlopen("libvulkan.so.1", RTLD_NOW | RTLD_LOCAL);
    if (!lib) {
        printf("libvulkan.so: 加载失败 (%s)\n", dlerror());
        return 2;
    }
    PFN_vkCreateInstance pCreateInstance = (PFN_vkCreateInstance)dlsym(lib, "vkCreateInstance");
    PFN_vkDestroyInstance pDestroyInstance = (PFN_vkDestroyInstance)dlsym(lib, "vkDestroyInstance");
    PFN_vkEnumeratePhysicalDevices pEnum = (PFN_vkEnumeratePhysicalDevices)dlsym(lib, "vkEnumeratePhysicalDevices");
    PFN_vkGetPhysicalDeviceProperties pProps = (PFN_vkGetPhysicalDeviceProperties)dlsym(lib, "vkGetPhysicalDeviceProperties");
    PFN_vkEnumerateDeviceExtensionProperties pExts = (PFN_vkEnumerateDeviceExtensionProperties)dlsym(lib, "vkEnumerateDeviceExtensionProperties");
    PFN_vkGetPhysicalDeviceProperties2 pProps2 = (PFN_vkGetPhysicalDeviceProperties2)dlsym(lib, "vkGetPhysicalDeviceProperties2");
    if (!pCreateInstance || !pDestroyInstance || !pEnum || !pProps || !pExts) {
        printf("libvulkan.so: 缺少基础入口 (create=%p enum=%p props=%p exts=%p)\n",
               (void *)pCreateInstance, (void *)pEnum, (void *)pProps, (void *)pExts);
        return 3;
    }
    VkApplicationInfo ai;
    memset(&ai, 0, sizeof(ai));
    ai.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO;
    ai.pApplicationName = "winshell-vkprobe";
    ai.applicationVersion = 1;
    ai.pEngineName = "WinShell";
    ai.engineVersion = 1;
    ai.apiVersion = VK_API_VERSION_1_1;
    VkInstanceCreateInfo ci;
    memset(&ci, 0, sizeof(ci));
    ci.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
    ci.pApplicationInfo = &ai;
    VkInstance inst = VK_NULL_HANDLE;
    VkResult r = pCreateInstance(&ci, NULL, &inst);
    if (r != VK_SUCCESS) {
        ai.apiVersion = VK_API_VERSION_1_0;
        r = pCreateInstance(&ci, NULL, &inst);
    }
    if (r != VK_SUCCESS) {
        printf("vkCreateInstance 失败: VkResult=%d\n", (int)r);
        return 4;
    }
    uint32_t n = 0;
    r = pEnum(inst, &n, NULL);
    printf("Vulkan loader: libvulkan.so 可用，实例创建成功\n");
    if (r != VK_SUCCESS) {
        printf("vkEnumeratePhysicalDevices(count) 失败: %d\n", (int)r);
        pDestroyInstance(inst, NULL);
        return 5;
    }
    printf("物理设备数量: %u\n", n);
    VkPhysicalDevice devs[8];
    if (n > 8) n = 8;
    if (n > 0) pEnum(inst, &n, devs);
    for (uint32_t i = 0; i < n; i++) {
        VkPhysicalDeviceProperties p;
        memset(&p, 0, sizeof(p));
        pProps(devs[i], &p);
        uint32_t driverID = 0xFFFFFFFFu;
        char driverName[64];
        memset(driverName, 0, sizeof(driverName));
        if (pProps2) {
            VkPhysicalDeviceDriverProperties drv;
            memset(&drv, 0, sizeof(drv));
            drv.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRIVER_PROPERTIES;
            VkPhysicalDeviceProperties2 p2;
            memset(&p2, 0, sizeof(p2));
            p2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
            p2.pNext = &drv;
            pProps2(devs[i], &p2);
            p = p2.properties;
            driverID = (uint32_t)drv.driverID;
            snprintf(driverName, sizeof(driverName), "%s %s", drv.driverName, drv.driverInfo);
        }
        char av[32], dv[32];
        vkver(p.apiVersion, av, sizeof(av));
        vkver(p.driverVersion, dv, sizeof(dv));
        printf("device[%u]: %s\n", i, p.deviceName);
        printf("  type=%s apiVersion=%s driverVersion=%s vendorID=0x%04x deviceID=0x%04x driverID=0x%08x (%s)\n",
               p.deviceType == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU ? "integrated" :
               p.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU ? "discrete" : "other",
               av, dv, p.vendorID, p.deviceID, driverID,
               driverID == 0xFFFFFFFFu ? "未提供(Vulkan<1.2)" : driver_id_name(driverID));
        if (driverName[0]) printf("  driver: %s\n", driverName);
        uint32_t ec = 0;
        if (pExts(devs[i], NULL, &ec, NULL) == VK_SUCCESS && ec > 0) {
            VkExtensionProperties *es = (VkExtensionProperties *)calloc(ec, sizeof(VkExtensionProperties));
            if (es && pExts(devs[i], NULL, &ec, es) == VK_SUCCESS) {
                const char *need[] = {
                    "VK_KHR_swapchain", "VK_KHR_maintenance1", "VK_EXT_custom_border_color",
                    "VK_EXT_robustness2", "VK_KHR_push_descriptor", "VK_EXT_depth_clip_enable",
                    "VK_KHR_create_renderpass2", "VK_KHR_timeline_semaphore", "VK_KHR_synchronization2",
                    "VK_KHR_dynamic_rendering", "VK_EXT_descriptor_indexing", "VK_KHR_external_memory_fd",
                    "VK_KHR_external_semaphore_fd", "VK_EXT_external_memory_dma_buf",
                    "VK_ANDROID_external_memory_android_hardware_buffer", "VK_KHR_image_format_list",
                    "VK_KHR_imageless_framebuffer", "VK_KHR_buffer_device_address", "VK_EXT_swapchain_colorspace"
                };
                int nn = (int)(sizeof(need) / sizeof(need[0]));
                printf("  扩展数量: %u\n", ec);
                for (int k = 0; k < nn; k++) {
                    int found = 0;
                    for (uint32_t e = 0; e < ec; e++) {
                        if (strcmp(es[e].extensionName, need[k]) == 0) { found = 1; break; }
                    }
                    printf("    [%s] %s\n", found ? "OK" : "--", need[k]);
                }
                if (verbose) {
                    for (uint32_t e = 0; e < ec; e++)
                        printf("      ext: %s (rev %u)\n", es[e].extensionName, es[e].specVersion);
                }
            }
            free(es);
        } else {
            printf("  扩展数量: 0 (枚举失败)\n");
        }
    }
    pDestroyInstance(inst, NULL);
    dlclose(lib);
    return n > 0 ? 0 : 6;
}
