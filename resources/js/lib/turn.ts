export interface ToolCall {
    id: string;
    name: string;
    arguments: Record<string, string>;
}

export interface ToolOutput {
    kind: 'text' | 'json' | 'content';
    value: unknown;
}

export interface ToolResult extends ToolCall {
    output: ToolOutput;
    failed: boolean;
    denied: boolean;
}

export interface Approval {
    id: string;
    tool: string;
    arguments: Record<string, string>;
}

export type TurnEvent =
    | { type: 'text'; data: { delta: string } }
    | { type: 'tool_call'; data: ToolCall }
    | { type: 'tool_result'; data: ToolResult }
    | { type: 'approval'; data: Approval[] }
    | { type: 'done'; data: Record<string, never> }
    | { type: 'error'; data: { message: string } };

function csrfToken(): string {
    const cookie = document.cookie.split('; ').find((entry) => entry.startsWith('XSRF-TOKEN='));

    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

async function errorMessage(response: Response): Promise<string> {
    try {
        const body = (await response.json()) as { message?: string };

        return body.message ?? 'That didn’t work. Try again.';
    } catch {
        return 'That didn’t work. Try again.';
    }
}

/** Post to the server and hand over each event of the nano's turn as it arrives. */
export async function streamTurn(url: string, body: unknown, onEvent: (event: TurnEvent) => void): Promise<void> {
    const response = await fetch(url, {
        method: 'POST',
        headers: {
            Accept: 'text/event-stream, application/json',
            'Content-Type': 'application/json',
            'X-Requested-With': 'XMLHttpRequest',
            'X-XSRF-TOKEN': csrfToken(),
        },
        body: JSON.stringify(body),
    });

    if (!response.ok || !response.body) {
        throw new Error(await errorMessage(response));
    }

    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let buffer = '';

    for (;;) {
        const { done, value } = await reader.read();

        if (done) {
            return;
        }

        buffer += value;

        const blocks = buffer.split('\n\n');
        buffer = blocks.pop() ?? '';

        for (const block of blocks) {
            const event = parseEvent(block);

            if (event) {
                onEvent(event);
            }
        }
    }
}

function parseEvent(block: string): TurnEvent | null {
    let type = '';
    const data: string[] = [];

    for (const line of block.split('\n')) {
        if (line.startsWith('event:')) {
            type = line.slice(6).trim();
        } else if (line.startsWith('data:')) {
            data.push(line.slice(5).trimStart());
        }
    }

    return type && data.length > 0 ? ({ type, data: JSON.parse(data.join('\n')) } as TurnEvent) : null;
}
