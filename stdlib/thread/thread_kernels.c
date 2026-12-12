/* thread_kernels.c — Threading primitives for std.thread
 *
 * Uses POSIX threads (Linux/macOS) or Windows threads.
 * Compile: cc -O2 -pthread -shared -o libthread.so thread_kernels.c  (Linux)
 *          cl /O2 /LD thread_kernels.c                              (Windows, limited)
 */

#include <stdlib.h>
#include <stdio.h>
#include <stdint.h>
#ifndef _WIN32
#include <unistd.h>
#include <time.h>
#endif

#ifdef _WIN32
#include <windows.h>
typedef HANDLE thread_t;
typedef CRITICAL_SECTION mutex_t;
#else
#include <pthread.h>
typedef pthread_t thread_t;
typedef pthread_mutex_t mutex_t;
#endif

/* Thread function type: int (*)(void*) */
typedef int (*thread_func_t)(void*);

/* Spawn a thread. Returns thread handle (as int). */
intptr_t spawn_thread(thread_func_t func, void* arg) {
#ifdef _WIN32
    HANDLE h = CreateThread(NULL, 0, (LPTHREAD_START_ROUTINE)func, arg, 0, NULL);
    return (intptr_t)h;
#else
    pthread_t t;
    if (pthread_create(&t, NULL, (void*(*)(void*))func, arg) != 0) return 0;
    return (intptr_t)t;
#endif
}

/* Join a thread. Returns the thread's exit code. */
int join_thread(intptr_t handle) {
#ifdef _WIN32
    DWORD exitCode;
    WaitForSingleObject((HANDLE)handle, INFINITE);
    GetExitCodeThread((HANDLE)handle, &exitCode);
    CloseHandle((HANDLE)handle);
    return (int)exitCode;
#else
    void *retval;
    pthread_join((pthread_t)handle, &retval);
    return (int)(intptr_t)retval;
#endif
}

/* Create a mutex. Returns handle. */
intptr_t create_mutex(void) {
#ifdef _WIN32
    CRITICAL_SECTION* m = (CRITICAL_SECTION*)malloc(sizeof(CRITICAL_SECTION));
    InitializeCriticalSection(m);
    return (intptr_t)m;
#else
    pthread_mutex_t* m = (pthread_mutex_t*)malloc(sizeof(pthread_mutex_t));
    pthread_mutex_init(m, NULL);
    return (intptr_t)m;
#endif
}

/* Lock mutex. */
void lock_mutex(intptr_t handle) {
#ifdef _WIN32
    EnterCriticalSection((CRITICAL_SECTION*)handle);
#else
    pthread_mutex_lock((pthread_mutex_t*)handle);
#endif
}

/* Unlock mutex. */
void unlock_mutex(intptr_t handle) {
#ifdef _WIN32
    LeaveCriticalSection((CRITICAL_SECTION*)handle);
#else
    pthread_mutex_unlock((pthread_mutex_t*)handle);
#endif
}

/* Destroy mutex. */
void destroy_mutex(intptr_t handle) {
#ifdef _WIN32
    DeleteCriticalSection((CRITICAL_SECTION*)handle);
    free((void*)handle);
#else
    pthread_mutex_destroy((pthread_mutex_t*)handle);
    free((void*)handle);
#endif
}

/* Get number of CPU cores. */
int cpu_count(void) {
#ifdef _WIN32
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    return (int)si.dwNumberOfProcessors;
#else
    return (int)sysconf(_SC_NPROCESSORS_ONLN);
#endif
}

/* Sleep for milliseconds. */
void sleep_ms(int ms) {
#ifdef _WIN32
    Sleep(ms);
#else
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (ms % 1000) * 1000000L;
    nanosleep(&ts, NULL);
#endif
}
