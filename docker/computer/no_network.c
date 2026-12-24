/* Keeps the desktop's screen off the network, because programs on the desktop can tell it to connect. */
#define _GNU_SOURCE
#include <errno.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

int socket(int domain, int type, int protocol) {
    if (domain != AF_UNIX) {
        errno = EAFNOSUPPORT;
        return -1;
    }

    return (int)syscall(SYS_socket, domain, type, protocol);
}
