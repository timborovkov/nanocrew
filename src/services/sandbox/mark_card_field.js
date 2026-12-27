// Called with what goes in the field that has the keyboard, in `paying.rs`.
(part) => {
    const refuse = (why) => {
        throw new Error(`nanocrew: ${why}`);
    };
    let field = document.activeElement;
    while (field?.shadowRoot?.activeElement) field = field.shadowRoot.activeElement;

    const { getAttribute, setAttribute } = Element.prototype;
    const isList = field instanceof HTMLSelectElement;
    const takes = ['text', 'tel', 'number', 'password', 'search', 'month'];

    if (field instanceof HTMLIFrameElement) refuse('frame');
    if (!isList && !(field instanceof HTMLInputElement && takes.includes(field.type)))
        refuse('another field');
    if (field.readOnly || field.disabled) refuse('locked');

    const kind = (getAttribute.call(field, 'autocomplete') ?? '')
        .toLowerCase()
        .match(/\bcc-[a-z-]+/);
    const words = [
        ...['name', 'id', 'placeholder', 'aria-label', 'title'].map((name) =>
            getAttribute.call(field, name),
        ),
        ...[...(field.labels ?? [])].map((label) => label.textContent),
    ]
        .join(' ')
        .toLowerCase();
    // It only goes where a card's number is asked for, never in a search or a comment...
    const is = {
        number: [
            'cc-number',
            /card.{0,3}(number|num|no\b)|cc.?(number|num|no\b)|(?<![a-z])pan\b|karten.?n|carte.{0,12}num|num[eé]ro.{0,8}carte|n[uú]mero.{0,8}(tarjeta|cart)|kaart.?n|kortn|\bn\w*r karty|номер карты|カード番号|卡号/,
        ],
        security_code: [
            'cc-csc',
            /cvc|cvv|cvn|csc|(?<![a-z])cid\b|(security|card|verification).{0,3}(code|number|value)|pr[uü]f|cryptogramme|seguri|sicurezza|beveiliging|sikkerhed/,
        ],
    }[part];

    if (is) {
        const [name, looks] = is;

        if (isList || (kind ? kind[0] !== name : !looks.test(words))) refuse('no card field');
    }

    // Some have four boxes for the number...
    if (part === 'number' && field.maxLength > 0 && field.maxLength < 12) refuse('in parts');

    setAttribute.call(field, 'data-nanocrew-pay', part);
};
