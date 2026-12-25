import { Link, usePage } from '@inertiajs/react';
import { MessagesSquareIcon } from 'lucide-react';

import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import Speaker from '@/components/chat/Speaker';
import ToolLine, { ToolStatus, ToolText } from '@/components/chat/ToolLine';
import { countFiles } from '@/lib/files';
import type { ExchangePart } from '@/lib/teamwork';
import type { SharedProps } from '@/lib/types';

interface Props {
    part: ExchangePart;
    /** Its key in the chat. */
    name: string;
}

/** What two nanos said to each other: that one asked, or the words that came in from the other. */
export default function ExchangeEntry({ part, name: key }: Props) {
    const { crew, archived } = usePage<SharedProps>().props;
    const { name, nanoId, text, files, problem } = part;
    const other = [...crew, ...archived].find(({ id }) => id === nanoId);

    if (part.kind === 'received') {
        return (
            <Message
                name={key}
                from="peer"
                label={`Message from ${name}`}
                text={text}
                heading={<Speaker face={other} name={name} />}
                note={problem ? `Why: ${problem}` : undefined}
            >
                <Markdown inPassages text={text} />
                {files.length > 0 && <Files files={files} />}
            </Message>
        );
    }

    const title =
        files.length > 0
            ? `Messaged ${name}, with ${countFiles(files.length)}`
            : `Messaged ${name}`;

    return (
        <ToolLine
            icon={MessagesSquareIcon}
            title={title}
            status={<ToolStatus text={part.status} />}
        >
            <ToolText>{text}</ToolText>
            {files.length > 0 && <Files files={files} />}
            {other && (
                <Link
                    href={`/nanos/${other.id}`}
                    className="inline-block rounded-sm text-body-sm text-link underline underline-offset-3 outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75"
                >
                    Open {other.name}’s chat
                </Link>
            )}
        </ToolLine>
    );
}
