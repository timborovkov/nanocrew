// Called with the card, in `paying.rs`.
async ({ origin: site, began, seen, moved, parts, number, month, year, holder, code }) => {
    if (window !== window.top || location.origin !== site || performance.timeOrigin !== began)
        throw new Error(moved);

    const refuse = (why) => {
        throw new Error(`nanocrew: ${why}`);
    };
    const { getAttribute, setAttribute } = Element.prototype;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    const digits = (text) => text.replace(/\D/g, '');
    const marked = (root) =>
        [...root.querySelectorAll('*')].flatMap((one) => [
            ...(one.hasAttribute('data-nanocrew-pay') ? [one] : []),
            ...(one.shadowRoot ? marked(one.shadowRoot) : []),
        ]);
    const found = marked(document);
    const field = Object.fromEntries(
        parts.map((part) => {
            const those = found.filter(
                (one) => getAttribute.call(one, 'data-nanocrew-pay') === part,
            );

            if (those.length !== 1) refuse('another field');

            return [part, those[0]];
        }),
    );
    const leads = (address) => {
        try {
            return new URL(address, document.baseURI).origin;
        } catch {
            return '';
        }
    };
    const owners = new Set(Object.values(field).map((one) => one.form));
    const forms = [...owners].filter(Boolean);
    const buttons = [...document.querySelectorAll('[formaction], [formmethod]')].filter(
        (one) => one.form && owners.has(one.form),
    );
    const addresses = [
        ...forms.map((form) => getAttribute.call(form, 'action')),
        ...buttons.map((one) => one.getAttribute('formaction')),
    ].filter((address) => address && !/^\s*javascript:/i.test(address));

    if (addresses.some((address) => leads(address) !== location.origin)) refuse('elsewhere');

    // Or the browser would put the card in the page's address...
    forms
        .filter((form) => !/^(post|dialog)$/i.test(getAttribute.call(form, 'method') ?? ''))
        .forEach((form) => setAttribute.call(form, 'method', 'post'));
    buttons
        .filter((one) => one.hasAttribute('formmethod'))
        .forEach((one) => one.setAttribute('formmethod', 'post'));

    // Whatever has a currency beside it or two decimals. `lines_with_amounts` goes by the same...
    const digitsIn = "\\d(?:[\\d.,'’ \u00a0\u202f]*\\d)?";
    const amount = new RegExp(
        [
            `(?:\\p{Sc}|(?<!\\p{L})(?:[A-Z]{3}|kr\\.?|Fr\\.?|Rs\\.?))\\s?${digitsIn}`,
            `${digitsIn}\\s?(?:\\p{Sc}|(?:[A-Z]{3}|zł|kr|Kč|Ft|лв)(?!\\p{L}))`,
            "\\d[\\d.,'’ \u00a0\u202f]*[.,]\\d{2}(?![.,]?\\d)",
        ].join('|'),
        'gu',
    );
    const amountsIn = (text) => JSON.stringify(text.match(amount) ?? []);
    // Also those on buttons that have no text of their own...
    const amounts = () => {
        const pressed = [...document.querySelectorAll('input[type=submit], input[type=button]')];

        return amountsIn(
            [document.body?.innerText ?? '', ...pressed.map((one) => one.value)].join('\n'),
        );
    };

    // Going to the fields may have changed one already...
    if (amountsIn(document.body?.innerText ?? '') !== amountsIn(seen)) throw new Error(moved);

    const two = String(month).padStart(2, '0');
    const short = String(year).slice(-2);
    const hint = (one) =>
        [
            ...['placeholder', 'aria-label', 'pattern', 'title'].map((name) =>
                getAttribute.call(one, name),
            ),
            ...[...(one.labels ?? [])].map((label) => label.textContent),
        ].join(' ');
    const isLong = (one) => /yyyy|jjjj|aaaa|гггг/i.test(hint(one));

    const type = (into, value, secret) => {
        if (secret) {
            // So nobody can read it on the screen, and the browser doesn't remember it either...
            setAttribute.call(into, 'data-nanocrew-secret', '');
            setAttribute.call(into, 'autocomplete', 'off');
            into.type = 'password';
        }

        into.focus();
        into.select();
        document.execCommand('insertText', false, value);

        // Many put spaces or slashes in by themselves...
        const same = () =>
            /\d/.test(value)
                ? digits(into.value) === digits(value)
                : into.value.trim().toLowerCase() === value.trim().toLowerCase();

        if (!same()) {
            setValue.call(into, value);
            into.dispatchEvent(new Event('input', { bubbles: true }));
        }

        into.dispatchEvent(new Event('change', { bubbles: true }));

        if (!same()) refuse('typed too short');
    };
    const choose = (list, wanted) => {
        const reads = (text) => wanted.includes(Number.parseInt(text.trim(), 10));
        const options = [...list.options];
        const option =
            options.find((one) => reads(one.value) && reads(one.text)) ??
            options.find((one) => reads(one.text)) ??
            options.find((one) => reads(one.value));

        if (!option) refuse('typed no option');

        list.value = option.value;
        list.dispatchEvent(new Event('input', { bubbles: true }));
        list.dispatchEvent(new Event('change', { bubbles: true }));
    };
    const put = {
        name: (one) => type(one, holder),
        expiry: (one) => {
            if (one instanceof HTMLSelectElement) refuse('typed no option');
            if (one.type === 'month') {
                setValue.call(one, `${year}-${two}`);
                one.dispatchEvent(new Event('input', { bubbles: true }));
                one.dispatchEvent(new Event('change', { bubbles: true }));
            } else {
                type(one, `${two}/${isLong(one) ? year : short}`);
            }
        },
        expiry_month: (one) =>
            one instanceof HTMLSelectElement ? choose(one, [month]) : type(one, two),
        expiry_year: (one) =>
            one instanceof HTMLSelectElement
                ? choose(one, [year, Number(short)])
                : type(one, one.maxLength === 2 && !isLong(one) ? short : String(year)),
        number: (one) => type(one, number, true),
        security_code: (one) => type(one, code, true),
    };

    const before = amounts();
    let stopped = null;

    try {
        // What's secret comes last, so nothing of it is there if the rest doesn't fit...
        for (const part of Object.keys(put)) {
            if (field[part]) put[part](field[part]);
        }

        // Some work out a fee once they know the card...
        await new Promise((done) => setTimeout(done, 700));

        if (amounts() !== before) refuse('typed amount');
        if (digits(field.number.value) !== number || !field.number.isConnected)
            refuse('typed too short');

        // Some turn their fields back...
        for (const one of [field.number, field.security_code].filter(Boolean)) {
            if (one.type !== 'password') one.type = 'password';
        }
    } catch (error) {
        for (const one of [field.number, field.security_code].filter(Boolean)) {
            setValue.call(one, '');
            one.dispatchEvent(new Event('input', { bubbles: true }));
        }

        const why = String(error?.message ?? '');

        // The page's own scripts may have failed, and repeated what was typed. So nothing of that goes along...
        stopped = why.startsWith('nanocrew: ') ? why : 'nanocrew: typed';
    }

    if (stopped) throw new Error(stopped);
};
