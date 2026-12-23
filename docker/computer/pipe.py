"""Starts Chromium so that only the agent-browser that asked for it can drive it.

agent-browser wants a debugging port, and Chromium lets anyone use one. So Chromium gets a pipe, and this
passes it on over a port that takes a single connection, from whoever knows its secret, and then closes.
"""

import asyncio
import base64
import fcntl
import hashlib
import hmac
import os
import secrets
import sys

CHROMIUM = '/usr/bin/chromium'
PORT = '--remote-debugging-port'
PROFILE = '--user-data-dir='
MAX_MESSAGE_BYTES = 256 * 1024 * 1024
HANDSHAKE_SECONDS = 5
MAX_WAITING = 32
TEXT, CLOSE, PING, PONG = 1, 8, 9, 10


def start(arguments):
    """Chromium reads commands from its descriptor 3, and answers on 4."""
    commands, to_chromium = os.pipe()
    from_chromium, answers = os.pipe()
    pid = os.fork()

    if pid == 0:
        commands, answers = (fcntl.fcntl(end, fcntl.F_DUPFD_CLOEXEC, 10) for end in (commands, answers))
        os.dup2(commands, 3)
        os.dup2(answers, 4)
        os.execv(CHROMIUM, [CHROMIUM, '--remote-debugging-pipe', *arguments])

    os.close(commands)
    os.close(answers)

    return pid, to_chromium, from_chromium


async def shake_hands(reader, writer, path):
    """Whether this is a WebSocket for the secret path."""
    request = (await reader.readuntil(b'\r\n\r\n')).decode('latin-1').split('\r\n')
    method, asked, _ = request[0].split(' ', 2)
    headers = {name.strip().lower(): value.strip() for name, _, value in (line.partition(':') for line in request[1:])}
    key = headers.get('sec-websocket-key', '')

    if method != 'GET' or not key or not hmac.compare_digest(asked.encode('latin-1'), path.encode()):
        return False

    accepted = hashlib.sha1((key + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').encode()).digest()
    writer.write(
        b'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n'
        b'Sec-WebSocket-Accept: ' + base64.b64encode(accepted) + b'\r\n\r\n'
    )

    return True


async def wait_for_agent(path, announce):
    """Listen until agent-browser is there, and no longer."""
    found = asyncio.get_running_loop().create_future()
    waiting = []

    async def greet(reader, writer):
        # agent-browser says what it wants at once, so it's never the one that waited longest...
        waiting.append(writer)
        if len(waiting) > MAX_WAITING:
            waiting.pop(0).transport.abort()
        try:
            if await asyncio.wait_for(shake_hands(reader, writer, path), HANDSHAKE_SECONDS) and not found.done():
                found.set_result((reader, writer))
                return
        except (OSError, ValueError, EOFError, asyncio.LimitOverrunError, asyncio.TimeoutError):
            pass
        finally:
            if writer in waiting:
                waiting.remove(writer)
        writer.close()

    server = await asyncio.start_server(greet, '127.0.0.1', 0)
    announce(server.sockets[0].getsockname()[1])

    try:
        return await found
    finally:
        server.close()


def frame(kind, payload):
    size = len(payload)

    if size < 126:
        head = bytes([0x80 | kind, size])
    elif size < 65536:
        head = bytes([0x80 | kind, 126]) + size.to_bytes(2, 'big')
    else:
        head = bytes([0x80 | kind, 127]) + size.to_bytes(8, 'big')

    return head + payload


async def pass_commands(agent, reply, chromium):
    message = b''

    while True:
        first, second = await agent.readexactly(2)
        size = second & 127

        if size > 125:
            size = int.from_bytes(await agent.readexactly(2 if size == 126 else 8), 'big')
        if size > MAX_MESSAGE_BYTES or not second & 128:
            return

        mask = await agent.readexactly(4)
        masked = await agent.readexactly(size)
        pad = (mask * (size // 4 + 1))[:size]
        payload = (int.from_bytes(masked, 'big') ^ int.from_bytes(pad, 'big')).to_bytes(size, 'big')
        kind = first & 15

        if kind == CLOSE:
            return
        if kind == PING:
            reply.write(frame(PONG, payload))
        elif kind <= 2:
            message += payload

            if first & 128:
                chromium.write(message + b'\0')
                await chromium.drain()
                message = b''


async def pass_answers(chromium, reply):
    while True:
        message = await chromium.readuntil(b'\0')
        reply.write(frame(TEXT, message[:-1]))
        await reply.drain()


async def connect(to_chromium, from_chromium, profile):
    loop = asyncio.get_running_loop()
    answers = asyncio.StreamReader(limit=MAX_MESSAGE_BYTES)
    await loop.connect_read_pipe(lambda: asyncio.StreamReaderProtocol(answers), os.fdopen(from_chromium, 'rb'))
    transport, protocol = await loop.connect_write_pipe(asyncio.streams.FlowControlMixin, os.fdopen(to_chromium, 'wb'))
    commands = asyncio.StreamWriter(transport, protocol, None, loop)
    path = '/devtools/browser/' + secrets.token_urlsafe(32)

    def announce(port):
        # agent-browser reads this as soon as it's there, so it has to be whole...
        place = os.path.join(profile, 'DevToolsActivePort')
        with open(place + '.new', 'w', opener=lambda name, flags: os.open(name, flags, 0o600)) as file:
            file.write(f'{port}\n{path}')
        os.replace(place + '.new', place)

    async def serve():
        reader, writer = await wait_for_agent(path, announce)
        both = [
            asyncio.create_task(pass_commands(reader, writer, commands)),
            asyncio.create_task(pass_answers(answers, writer)),
        ]
        await asyncio.wait(both, return_when=asyncio.FIRST_COMPLETED)
        for task in both:
            task.cancel()
        await asyncio.gather(*both, return_exceptions=True)
        writer.close()

    # Chromium closes when its pipe does, so nothing stays open without agent-browser...
    ended = asyncio.create_task(wait_until_closed(transport))
    served = asyncio.create_task(serve())
    await asyncio.wait([served, ended], return_when=asyncio.FIRST_COMPLETED)
    transport.close()


async def wait_until_closed(transport):
    while not transport.is_closing():
        await asyncio.sleep(0.5)


def main():
    arguments = [argument for argument in sys.argv[1:] if not argument.startswith(PORT)]
    profile = next((argument[len(PROFILE) :] for argument in arguments if argument.startswith(PROFILE)), None)

    if profile is None or len(arguments) == len(sys.argv) - 1:
        os.execv(CHROMIUM, [CHROMIUM, *arguments])

    os.makedirs(profile, mode=0o700, exist_ok=True)
    pid, to_chromium, from_chromium = start(arguments)
    asyncio.run(connect(to_chromium, from_chromium, profile))
    sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) & 255)


main()
