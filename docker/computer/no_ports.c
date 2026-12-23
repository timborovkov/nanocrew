/* Keeps agent-browser from opening ports, because any program on the computer could use them. */
#define _GNU_SOURCE
#include <errno.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <unistd.h>

int listen(int fd, int backlog) {
    int domain = 0;
    socklen_t size = sizeof domain;

    if (getsockopt(fd, SOL_SOCKET, SO_DOMAIN, &domain, &size) == 0 && domain != AF_UNIX) {
        errno = EACCES;
        return -1;
    }

    return (int)syscall(SYS_listen, fd, backlog);
}
