// Called with what to type, in `signing_in.rs`.
({ origin: site, began, moved, kind, text }) => {
    if (location.origin !== site || performance.timeOrigin !== began) throw new Error(moved);

    const refuse = (why) => {
        throw new Error(`nanocrew: ${why}`);
    };
    const takes = {
        username: ['text', 'email', 'tel', 'url', 'search', 'number'],
        password: ['password'],
        code: ['text', 'tel', 'number', 'password'],
    }[kind];
    let field = document.activeElement;
    while (field?.shadowRoot?.activeElement) field = field.shadowRoot.activeElement;

    if (!(field instanceof HTMLInputElement) || !takes.includes(field.type))
        refuse('another field');
    if (field.readOnly || field.disabled) refuse('locked');

    const { form } = field;

    // Fields can be called what we'd ask the form for, so ask its class...
    const { getAttribute, setAttribute } = Element.prototype;
    const buttons = [...document.querySelectorAll('[formaction], [formmethod]')].filter(
        (one) => one.form === form,
    );

    if (kind !== 'username' && form) {
        const origin = (address) => {
            try {
                return new URL(address, document.baseURI).origin;
            } catch {
                return '';
            }
        };
        const addresses = [
            getAttribute.call(form, 'action'),
            ...buttons.map((one) => one.getAttribute('formaction')),
        ];
        const leads = addresses.filter((address) => address && !/^\s*javascript:/i.test(address));

        if (leads.some((address) => origin(address) !== location.origin)) refuse('elsewhere');

        // Or the browser would put it in the page's address...
        if (!/^(post|dialog)$/i.test(getAttribute.call(form, 'method') ?? ''))
            setAttribute.call(form, 'method', 'post');
        buttons
            .filter((one) => one.hasAttribute('formmethod'))
            .forEach((one) => one.setAttribute('formmethod', 'post'));
    }

    const type = (into, value) => {
        into.select();
        document.execCommand('insertText', false, value);

        if (into.value !== value) {
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(
                into,
                value,
            );
            into.dispatchEvent(new Event('input', { bubbles: true }));
        }

        into.dispatchEvent(new Event('change', { bubbles: true }));
    };

    // Some have a box for each digit...
    if (kind === 'code' && field.maxLength === 1) {
        const boxes = [...field.getRootNode().querySelectorAll('input')].filter(
            (one) => one.maxLength === 1 && one.form === form,
        );
        const from = boxes.indexOf(field);

        if (boxes.length - from < text.length) refuse('too short');

        [...text].forEach((digit, at) => {
            boxes[from + at].focus();
            type(boxes[from + at], digit);
        });

        return;
    }

    if (kind === 'password') field.setAttribute('data-nanocrew-secret', '');
    type(field, text);

    if (field.value !== text) refuse('too short');
};
