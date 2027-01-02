// A small coffee roaster and its three nanos. Everything here is made up, and the numbers add up.

/** What the model does next: say something, or use a tool, with something to say first. */
export type Step =
    string | { tool: string; input: object; say?: string } | ((results: string) => Step);

const use = (tool: string, input: object, say?: string): Step => ({ tool, input, say });

/** The part of an instruction that says which nano the model is thinking for. */
export const NANOS = {
    Pip: {
        role: 'Looks after customers',
        job: 'You answer the customers of a coffee roaster and write its newsletter.',
        glyph: 3,
        color: '#c2356b',
        picture: 'cat',
    },
    Scout: {
        role: 'Buys what we need',
        job: 'You find suppliers for a coffee roaster, compare their offers and order.',
        glyph: 24,
        color: '#4a5fd0',
        picture: 'fox',
    },
    Ledger: {
        role: 'Keeps the books',
        job: 'You keep the books of a coffee roaster and look for costs that seem wrong.',
        glyph: 11,
        color: '#0d7a64',
        picture: 'owl',
    },
} as const;

export type Name = keyof typeof NANOS;

export const ASKED = {
    costs: 'What did November cost us? Make a page I can show Jonas.',
    refund: 'Yes, please write to them and ask for it back.',
    order: 'We’re running low on the Colombian. Can you order two sacks from Northern Greens again?',
    monday: 'Yes, Monday is fine. Tell her we’ll add a small bag of the new Ethiopian.',
    tasting: 'Make us a small app to note how each coffee tasted, so Jonas and I can both use it.',
    box: '@Scout @Ledger What would a gift box with three small bags cost us?',
    text: 'Love it! @Pip can you write a line for the shop?',
} as const;

/** What there's to do at the roastery. */
export const TASKS: {
    title: string;
    status: 'todo' | 'doing' | 'review' | 'done';
    who: 'Mara' | 'Jonas';
    priority?: 'high';
    /** In how many days it's due. */
    days?: number;
}[] = [
    { title: 'Order boxes for the gift set', status: 'todo', who: 'Mara', days: 4 },
    { title: 'Call Café Lind about 6 kg a week', status: 'todo', who: 'Jonas', priority: 'high' },
    { title: 'Clean the roaster’s chimney', status: 'todo', who: 'Jonas' },
    { title: 'Roast profile for the new Ethiopian', status: 'doing', who: 'Jonas' },
    { title: 'Photos of the gift box', status: 'doing', who: 'Mara', days: 2 },
    { title: 'Label text for the gift box', status: 'review', who: 'Mara' },
    { title: 'Pay the November invoices', status: 'done', who: 'Mara' },
    { title: 'Fix the grinder in the shop', status: 'done', who: 'Jonas' },
];

export const ROUTINE = {
    name: 'Morning round',
    instruction: 'Look through the new mail and tell me what matters today.',
    when: { kind: 'weekdays', time: '08:00' },
};

const costs = [
    {
        kind: 'chart',
        title: 'Costs by month',
        chart: 'bar',
        unit: '€',
        labels: ['Jul', 'Aug', 'Sep', 'Oct', 'Nov'],
        series: [
            { name: 'Green coffee', values: [8900, 7600, 9400, 9900, 11280] },
            { name: 'Everything else', values: [6200, 6050, 6900, 7200, 7360] },
        ],
    },
    {
        kind: 'cards',
        cards: [
            {
                label: 'Spent',
                value: '€18,640',
                note: '9% more than October',
                tone: 'warning',
            },
            { label: 'Still to pay', value: '€2,150', note: '3 invoices' },
        ],
    },
    {
        kind: 'table',
        title: 'What went up',
        columns: ['Supplier', 'October', 'November'],
        rows: [
            ['Northern Greens', '€6,100', '€7,340'],
            ['Parcel courier', '€1,480', '€1,905'],
            ['Electricity', '€690', '€742'],
        ],
    },
];

const TASTED: [coffee: string, roast: string, notes: string, stars: number][] = [
    ['Ethiopian, Guji', 'Light', 'Blueberry, jasmine, honey', 5],
    ['Colombian, Huila', 'Medium', 'Caramel, red apple', 4],
    ['Kenyan, Nyeri', 'Light', 'Blackcurrant, a little sharp', 3],
    ['Brazilian, Cerrado', 'Dark', 'Hazelnut, cocoa', 4],
];

const TASTING = `<!doctype html>
<meta name="viewport" content="width=device-width">
<style>
:root { color-scheme: light dark; font: 16px/1.5 system-ui; }
body { max-width: 40rem; margin: auto; padding: 24px 20px; }
h1 { font-size: 1.6rem; margin: 0 0 4px; }
p { margin: 0; opacity: .7; }
li { list-style: none; padding: 16px; margin-top: 12px; border-radius: 16px; background: color-mix(in srgb, CanvasText 6%, Canvas); }
ul { margin: 20px 0; padding: 0; }
b { display: flex; justify-content: space-between; gap: 12px; }
i { font-style: normal; color: light-dark(#b45309, #fbbf24); white-space: nowrap; }
button { width: 100%; padding: 14px; border: 0; border-radius: 14px; font: inherit; font-weight: 600; color: #fff; background: #7c3f1d; }
</style>
<h1>Tasting notes</h1>
<p>Four coffees this week</p>
<ul>
${TASTED.map(
    ([coffee, roast, notes, stars]) =>
        `<li><b>${coffee}<i>${'★'.repeat(stars)}${'☆'.repeat(5 - stars)}</i></b><p>${roast}. ${notes}</p></li>`,
).join('\n')}
</ul>
<button>Add a coffee</button>`;

const refund = `Hello,

In November you charged us twice for 14 parcels to Norway, €212 in all. Could you take that off the next invoice?

Kind regards,
Mara Lindqvist, Halden Coffee`;

export const PLANS: Record<Name, [asked: string, steps: Step[]][]> = {
    Ledger: [
        [
            ASKED.costs,
            [
                // Most chats never need a page, so it gets the tools for one first...
                use('find_tools', { query: 'artifacts' }),
                use('make_page', { title: 'Costs in November', blocks: costs }),
                'November came to **€18,640**, 9% more than October. Two things stand out:\n\n- **Green coffee** is up by €1,380. The Colombian went from €7.10 to €8.45 a kilo.\n- **The courier** charged us twice for 14 parcels to Norway, €212 in all.\n\nThe page has the rest, by month and by supplier. Shall I ask the courier for the €212 back?',
            ],
        ],
        [
            ASKED.refund,
            [
                use('mail__send_email', {
                    to: 'invoices@parcel-courier.example',
                    subject: '14 parcels charged twice in November',
                    text: refund,
                }),
            ],
        ],
        [
            ASKED.box,
            [
                'With that box, each one costs us **€6.00**: €3.80 for the coffee, €1.35 for box and label, €0.85 for packing.\n\nAt €16.80 with 20% tax, €8.00 is left.',
            ],
        ],
    ],
    Scout: [
        [
            ASKED.tasting,
            [
                use('find_tools', { query: 'artifacts' }),
                use('make_artifact', { title: 'Tasting notes', kind: 'html', source: TASTING }),
                'Here it is. You both see the same notes, and it keeps them.',
            ],
        ],
        [
            ASKED.order,
            [
                use('open_page', { address: 'http://northerngreens.example' }),
                (results) =>
                    use('type_text', {
                        site: 'http://northerngreens.example',
                        target: reference(results, 'Sacks'),
                        label: 'Sacks',
                        text: '2',
                        submit: false,
                    }),
                (results) =>
                    use(
                        'click',
                        {
                            site: 'http://northerngreens.example',
                            target: reference(results, 'Place order'),
                            label: 'Place order',
                        },
                        'They still have it, for €8.45 a kilo. Two sacks come to **€1,052** with delivery, and would be here on Thursday. Shall I order them?',
                    ),
            ],
        ],
        [ASKED.box, ['**Boxwerk** is the cheapest of three, at €1.15 a box and €0.20 a label.']],
    ],
    Pip: [
        [
            ROUTINE.instruction,
            [
                use('mail__list_emails', { folder: 'Inbox', since: 'yesterday' }),
                'Good morning! Two things matter today:\n\n- **Café Lind** wants 6 kg a week from next month, twice as much as now. I’d say yes.\n- **Ida Holm** asks if her parcel can come on Monday instead of Friday. That works.\n\nThe other nine are orders, and they’re all on their way. Shall I answer Ida?',
            ],
        ],
        [
            ASKED.monday,
            [
                '“Dear Ida, Monday is fine, and there’s a small bag of our new Ethiopian in it.” Shall I send it?',
            ],
        ],
        [
            ASKED.text,
            [
                '**Three mornings in one box.** A bright one from Ethiopia, a round one from Colombia, and a dark one for lazy Sundays.',
            ],
        ],
    ],
};

/** What the browser calls something on the page, such as e5. */
function reference(results: string, label: string): string {
    const line = results
        .split(/\\n|\n/)
        .findLast((line) => line.includes(label) && line.includes('ref='));

    return /ref=(e\d+)/.exec(line ?? '')?.[1] ?? 'e0';
}

/** What the mail service says it can do. */
export const MAIL = [
    {
        name: 'list_emails',
        description: 'List the emails in a folder.',
        annotations: { readOnlyHint: true },
        inputSchema: {
            type: 'object',
            properties: { folder: { type: 'string' }, since: { type: 'string' } },
        },
    },
    {
        name: 'send_email',
        description: 'Send an email.',
        inputSchema: {
            type: 'object',
            properties: {
                to: { type: 'string' },
                subject: { type: 'string' },
                text: { type: 'string' },
            },
            required: ['to', 'subject', 'text'],
        },
    },
];

/** The supplier's shop, which runs on Scout's own computer. */
export const SHOP = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>Colombia Huila – Northern Greens</title>
<style>
    body { margin: 0; font: 24px/1.4 system-ui, sans-serif; color: #17301f; background: #f3f6ef; }
    header { display: flex; justify-content: space-between; align-items: baseline; padding: 26px 64px; font-size: 30px; font-weight: 700; color: #fff; background: #23533a; }
    header span { font-size: 22px; font-weight: 400; }
    main { display: flex; gap: 64px; padding: 56px 64px; }
    .sack { flex: 0 0 400px; height: 460px; border-radius: 16px; background: #dfe6d3; }
    h1 { margin: 0 0 8px; font-size: 52px; line-height: 1.1; }
    p { margin: 0 0 28px; font-size: 26px; }
    label { font-weight: 600; }
    input { width: 96px; margin-left: 16px; padding: 10px 14px; font: inherit; text-align: right; border: 2px solid #23533a; border-radius: 8px; }
    dl { display: grid; grid-template-columns: 1fr auto; gap: 8px 48px; max-width: 520px; margin: 32px 0; }
    dd { margin: 0; text-align: right; }
    dl :nth-last-child(-n + 2) { font-weight: 700; }
    button { padding: 16px 40px; font: inherit; font-weight: 700; color: #fff; background: #23533a; border: 0; border-radius: 8px; }
</style>
<header>Northern Greens <span>Halden Coffee</span></header>
<main>
    <svg class="sack" viewBox="0 0 400 460" aria-hidden="true">
        <path d="M95 100q105 38 210 0 42 150 12 290-117 34-234 0-30-140 12-290z" fill="#c9a36b" />
        <path d="M112 62q88 26 176 0l17 38q-105 38-210 0z" fill="#b58d55" />
        <path d="M100 108q100 34 200 0" fill="none" stroke="#8a6636" stroke-width="7" />
        <g fill="#23533a"><ellipse cx="172" cy="232" rx="27" ry="42" transform="rotate(-24 172 232)" /><ellipse cx="234" cy="268" rx="27" ry="42" transform="rotate(24 234 268)" /></g>
        <g fill="none" stroke="#c9a36b" stroke-width="6"><path d="M158 200q26 28 28 64" /><path d="M250 236q-28 24-32 64" /></g>
    </svg>
    <div>
        <h1>Colombia Huila</h1>
        <p>Washed, harvest 2026. €8.45 a kilo.</p>
        <label>Sacks <input id="sacks" inputmode="numeric" value="1"></label> of 60 kg
        <dl>
            <dt>Coffee</dt><dd id="coffee"></dd>
            <dt>Delivery</dt><dd>€38.00</dd>
            <dt>Total</dt><dd id="total"></dd>
        </dl>
        <button type="button">Place order</button>
    </div>
</main>
<script>
    const euros = (amount) => '€' + amount.toLocaleString('en', { minimumFractionDigits: 2 });
    function add() {
        const coffee = Number(sacks.value) * 60 * 8.45;
        document.getElementById('coffee').textContent = euros(coffee);
        document.getElementById('total').textContent = euros(coffee + 38);
    }
    sacks.addEventListener('input', add);
    add();
</script>
</html>
`;
