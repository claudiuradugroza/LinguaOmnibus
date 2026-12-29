/* net_kernels.c - TCP sockets for std.net (Winsock on Windows, BSD sockets).
 *
 * The C backend embeds this file; the functions are called from LO through
 * extern declarations in stdlib/net/net.lo.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET lo_socket_t;
#define LO_INVALID_SOCKET INVALID_SOCKET
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int lo_socket_t;
#define LO_INVALID_SOCKET (-1)
#endif

static void lo_net_init(void) {
#ifdef _WIN32
    static int done = 0;
    if (!done) {
        WSADATA data;
        WSAStartup(MAKEWORD(2, 2), &data);
        done = 1;
    }
#endif
}

static void lo_net_close(lo_socket_t socket_fd) {
#ifdef _WIN32
    closesocket(socket_fd);
#else
    close(socket_fd);
#endif
}

/* Bind and listen on 127.0.0.1:port. Returns the listening socket or -1. */
int64_t net_listen(int32_t port) {
    lo_net_init();
    lo_socket_t fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd == LO_INVALID_SOCKET) return -1;
    int yes = 1;
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, (const char *)&yes, sizeof(yes));
    struct sockaddr_in address;
    memset(&address, 0, sizeof(address));
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    address.sin_port = htons((unsigned short)port);
    if (bind(fd, (struct sockaddr *)&address, sizeof(address)) != 0) {
        lo_net_close(fd);
        return -1;
    }
    if (listen(fd, 8) != 0) {
        lo_net_close(fd);
        return -1;
    }
    return (int64_t)fd;
}

/* Accept one connection. Returns the client socket or -1. */
int64_t net_accept(int64_t fd) {
    lo_socket_t client = accept((lo_socket_t)fd, 0, 0);
    return client == LO_INVALID_SOCKET ? -1 : (int64_t)client;
}

/* Read one request (up to 8 KiB) into a fresh GC leaf string. */
const char *net_read(int64_t fd) {
    char *buffer = (char *)lo_alloc(8193, 8);
    if (!buffer) return "";
    int n = recv((lo_socket_t)fd, buffer, 8192, 0);
    if (n < 0) n = 0;
    buffer[n] = 0;
    return buffer;
}

/* Write an entire string. Returns the number of bytes sent. */
int32_t net_write(int64_t fd, const char *data) {
    size_t length = strlen(data);
    size_t sent = 0;
    while (sent < length) {
        int n = send((lo_socket_t)fd, data + sent, (int)(length - sent), 0);
        if (n <= 0) break;
        sent += (size_t)n;
    }
    return (int32_t)sent;
}

void net_close(int64_t fd) {
    lo_net_close((lo_socket_t)fd);
}
