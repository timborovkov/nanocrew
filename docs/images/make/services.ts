import { ASKED, MAIL, NANOS, PLANS } from './story';
import type { Name, Step } from './story';

interface Part {
    role: string;
    type: string;
    text?: string;
    content?: unknown;
}

interface Prompt {
    model: string;
    system: unknown;
    messages: { role: string; content: string | Part[] }[];
}

/** Stands in for the model's provider and for a mail service, so nothing leaves this machine. */
export function startServices() {
    return Bun.serve({
        port: 0,
        hostname: '127.0.0.1',
        idleTimeout: 60,
        routes: {
            '/v1/messages': {
                POST: async (request) => answer((await request.json()) as Prompt),
            },
            '/mail': { POST: async (request) => mail((await request.json()) as Call) },
        },
        fetch: () => new Response(null, { status: 405 }),
    });
}

async function answer(prompt: Prompt): Promise<Response> {
    const parts = prompt.messages.flatMap(({ role, content }) =>
        typeof content === 'string'
            ? [{ role, type: 'text', text: content }]
            : content.map((part) => ({ ...part, role })),
    );
    const asked = parts.findLastIndex(({ role, type }) => role === 'user' && type === 'text');
    const results = parts.slice(asked).filter(({ type }) => type === 'tool_result');
    const said = parts[asked]?.text ?? '';
    const nano = nanoIn(JSON.stringify(prompt.system));
    const plan = PLANS[nano]
        .toSorted(([one], [other]) => said.lastIndexOf(other) - said.lastIndexOf(one))
        .find(([text]) => said.includes(text));

    // It counts with what Scout found, so Scout goes first...
    if (nano === 'Ledger' && plan?.[0] === ASKED.box) {
        await Bun.sleep(3000);
    }

    return stream(
        prompt.model,
        plan?.[1][results.length] ?? 'Done.',
        JSON.stringify(results.at(-1)?.content),
    );
}

function nanoIn(system: string): Name {
    const names = Object.keys(NANOS) as Name[];

    return names.find((name) => system.includes(NANOS[name].job)) ?? 'Pip';
}

/** One reply, in the form Anthropic streams it. */
function stream(model: string, planned: Step, results: string): Response {
    let step = planned;

    while (typeof step === 'function') {
        step = step(results);
    }

    const { say, ...call } = typeof step === 'string' ? { say: step } : step;
    const blocks = [
        ...(say
            ? [
                  [
                      { type: 'text', text: '' },
                      { type: 'text_delta', text: say },
                  ],
              ]
            : []),
        ...('tool' in call
            ? [
                  [
                      {
                          type: 'tool_use',
                          id: `toolu_${Bun.randomUUIDv7()}`,
                          name: call.tool,
                          input: {},
                      },
                      { type: 'input_json_delta', partial_json: JSON.stringify(call.input) },
                  ],
              ]
            : []),
    ];
    const events = [
        {
            type: 'message_start',
            message: {
                id: 'message',
                type: 'message',
                role: 'assistant',
                model,
                content: [],
                usage: { input_tokens: 900, output_tokens: 1 },
            },
        },
        ...blocks.flatMap(([block, delta], index) => [
            { type: 'content_block_start', index, content_block: block },
            { type: 'content_block_delta', index, delta },
            { type: 'content_block_stop', index },
        ]),
        {
            type: 'message_delta',
            delta: { stop_reason: 'tool' in call ? 'tool_use' : 'end_turn', stop_sequence: null },
            usage: { output_tokens: 90 },
        },
        { type: 'message_stop' },
    ];

    return new Response(
        events.map((event) => `event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`).join(''),
        { headers: { 'content-type': 'text/event-stream' } },
    );
}

interface Call {
    id?: number;
    method: string;
}

/** An MCP server. */
function mail({ id, method }: Call): Response {
    const results: Record<string, object> = {
        initialize: {
            protocolVersion: '2025-11-25',
            capabilities: { tools: {} },
            serverInfo: { name: 'mail', version: '1' },
        },
        'tools/list': { tools: MAIL },
        'tools/call': { content: [{ type: 'text', text: '11 new emails, 9 of them orders.' }] },
    };

    if (id === undefined) {
        return new Response(null, { status: 202 });
    }

    return Response.json({
        jsonrpc: '2.0',
        id,
        ...(results[method]
            ? { result: results[method] }
            : { error: { code: -32601, message: 'Method not found' } }),
    });
}
