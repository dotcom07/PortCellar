#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan.h>
#include <stdio.h>
int main(void) {
    HMODULE library = LoadLibraryA("vulkan-1.dll");
    if (!library) return 1;
#define LOAD(name) PFN_##name name = (PFN_##name)GetProcAddress(library, #name); if (!name) return 2
    LOAD(vkCreateInstance);
    LOAD(vkEnumeratePhysicalDevices);
    LOAD(vkGetPhysicalDeviceProperties);
    LOAD(vkCreateDevice);
    LOAD(vkDestroyDevice);
    LOAD(vkDestroyInstance);
    VkInstanceCreateInfo ci = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
    VkInstance instance;
    if (vkCreateInstance(&ci, NULL, &instance) != VK_SUCCESS) return 3;
    uint32_t count = 8;
    VkPhysicalDevice gpu[8];
    if (vkEnumeratePhysicalDevices(instance, &count, gpu) != VK_SUCCESS || !count) return 4;
    VkPhysicalDeviceProperties props;
    vkGetPhysicalDeviceProperties(gpu[0], &props);
    float priority = 1.f;
    VkDeviceQueueCreateInfo queue = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, NULL, 0, 0, 1, &priority};
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, NULL, 0, 1, &queue};
    VkDevice device;
    if (vkCreateDevice(gpu[0], &di, NULL, &device) != VK_SUCCESS) return 5;
    printf("Vulkan device=%s vendor=%04x\n", props.deviceName, props.vendorID);
    vkDestroyDevice(device, NULL);
    vkDestroyInstance(instance, NULL);
    return props.vendorID != 0x106b;
}
