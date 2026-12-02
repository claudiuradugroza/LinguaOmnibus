/* gpu.c - GPU backend (OpenCL) for Lingua Omnibus LLM
 *
 * Provides GPU-accelerated matmul via OpenCL. Falls back to CPU if
 * OpenCL is unavailable. Compile with -lOpenCL on Linux/macOS.
 * On Windows, link against OpenCL.lib (Intel/AMD/NVIDIA SDK).
 *
 * Compile: cc -O2 gpu.c -o libgpu.so -shared -lOpenCL
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(HAVE_OPENCL)
#  ifdef __APPLE__
#    include <OpenCL/opencl.h>
#  else
#    include <CL/cl.h>
#  endif
#else
/* OpenCL not available: provide minimal stub types so the file compiles. */
typedef int cl_int;
typedef void* cl_platform_id;
typedef void* cl_device_id;
typedef void* cl_context;
typedef void* cl_command_queue;
typedef void* cl_program;
typedef void* cl_kernel;
typedef void* cl_mem;
#define CL_SUCCESS 0
#endif

static int gpu_available = 0;
static cl_platform_id platform = NULL;
static cl_device_id device = NULL;
static cl_context context = NULL;
static cl_command_queue queue = NULL;
static cl_program program = NULL;
static cl_kernel matmul_kernel = NULL;

static const char *kernel_src =
"__kernel void matmul(__global const float* A, __global const float* B, "
"__global float* C, int M, int N, int K) {"
"    int row = get_global_id(0);"
"    int col = get_global_id(1);"
"    if (row < M && col < N) {"
"        float s = 0.0f;"
"        for (int k = 0; k < K; k++) s += A[row*K+k] * B[k*N+col];"
"        C[row*N+col] = s;"
"    }"
"}";

int gpu_init(void) {
#if !defined(HAVE_OPENCL)
    gpu_available = 0;
    return -1;
#else
    cl_int err;
    cl_uint num_platforms;
    err = clGetPlatformIDs(1, &platform, &num_platforms);
    if (err != CL_SUCCESS || num_platforms == 0) { gpu_available = 0; return -1; }
    err = clGetDeviceIDs(platform, CL_DEVICE_TYPE_GPU, 1, &device, NULL);
    if (err != CL_SUCCESS) {
        /* fall back to CPU device */
        err = clGetDeviceIDs(platform, CL_DEVICE_TYPE_CPU, 1, &device, NULL);
        if (err != CL_SUCCESS) { gpu_available = 0; return -1; }
    }
    context = clCreateContext(NULL, 1, &device, NULL, NULL, &err);
    if (!context) { gpu_available = 0; return -1; }
    queue = clCreateCommandQueue(context, device, 0, &err);
    if (!queue) { gpu_available = 0; return -1; }
    /* build program */
    size_t src_len = strlen(kernel_src);
    program = clCreateProgramWithSource(context, 1, &kernel_src, &src_len, &err);
    if (!program) { gpu_available = 0; return -1; }
    err = clBuildProgram(program, 1, &device, NULL, NULL, NULL);
    if (err != CL_SUCCESS) {
        size_t log_size;
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, 0, NULL, &log_size);
        char *log = (char *)malloc(log_size);
        clGetProgramBuildInfo(program, device, CL_PROGRAM_BUILD_LOG, log_size, log, NULL);
        fprintf(stderr, "OpenCL build log: %s\n", log);
        free(log);
        gpu_available = 0;
        return -1;
    }
    matmul_kernel = clCreateKernel(program, "matmul", &err);
    if (!matmul_kernel) { gpu_available = 0; return -1; }
    gpu_available = 1;
    return 0;
#endif
}

int gpu_available_check(void) { return gpu_available; }

/* GPU matmul: C[M,N] = A[M,K] * B[K,N] (row-major). Falls back to CPU. */
void gpu_matmul(const float *A, const float *B, float *C, int M, int N, int K) {
    if (!gpu_available) {
        /* CPU fallback */
        for (int i = 0; i < M; i++)
            for (int j = 0; j < N; j++) {
                float s = 0.0f;
                for (int k = 0; k < K; k++) s += A[i*K+k] * B[k*N+j];
                C[i*N+j] = s;
            }
        return;
    }
#if defined(HAVE_OPENCL)
    cl_int err;
    size_t bytesA = M * K * sizeof(float);
    size_t bytesB = K * N * sizeof(float);
    size_t bytesC = M * N * sizeof(float);
    cl_mem bufA = clCreateBuffer(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, bytesA, (void*)A, &err);
    cl_mem bufB = clCreateBuffer(context, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, bytesB, (void*)B, &err);
    cl_mem bufC = clCreateBuffer(context, CL_MEM_WRITE_ONLY, bytesC, NULL, &err);

    clSetKernelArg(matmul_kernel, 0, sizeof(cl_mem), &bufA);
    clSetKernelArg(matmul_kernel, 1, sizeof(cl_mem), &bufB);
    clSetKernelArg(matmul_kernel, 2, sizeof(cl_mem), &bufC);
    clSetKernelArg(matmul_kernel, 3, sizeof(int), &M);
    clSetKernelArg(matmul_kernel, 4, sizeof(int), &N);
    clSetKernelArg(matmul_kernel, 5, sizeof(int), &K);

    size_t global[2] = { (size_t)M, (size_t)N };
    clEnqueueNDRangeKernel(queue, matmul_kernel, 2, NULL, global, NULL, 0, NULL, NULL);
    clFinish(queue);
    clEnqueueReadBuffer(queue, bufC, CL_TRUE, 0, bytesC, C, 0, NULL, NULL);

    clReleaseMemObject(bufA);
    clReleaseMemObject(bufB);
    clReleaseMemObject(bufC);
#endif
}

int gpu_available_status(void) { return gpu_available; }