import ToolInput from '@/components/chat/ToolInput';
import type { Email } from '@/lib/emails';
import { reveal } from '@/lib/reveal';

interface Props {
    email: Email;
    /** What else the call sends. */
    more?: string;
}

/** An email that a call sends or saves. Only its text is under the line, so it can't pass for the rest. */
export default function EmailInput({ email, more }: Props) {
    return (
        <ToolInput text={reveal(email.text)} prose>
            <div className="space-y-1.5 border-b border-input px-3 py-2">
                <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-body-sm">
                    {email.lines.map(([label, value]) => (
                        <div key={label} className="contents">
                            <dt className="text-muted-foreground">{label}</dt>
                            <dd className="break-words whitespace-pre-wrap">{reveal(value)}</dd>
                        </div>
                    ))}
                </dl>
                {more && (
                    <pre className="font-mono text-label leading-4.5 break-words whitespace-pre-wrap">
                        {more}
                    </pre>
                )}
            </div>
        </ToolInput>
    );
}
