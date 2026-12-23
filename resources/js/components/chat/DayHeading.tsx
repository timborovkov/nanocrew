/** Says when the messages under it were sent. */
export default function DayHeading({ text }: { text: string | undefined }) {
    return text && <h2 className="chat-note select-none">{text}</h2>;
}
