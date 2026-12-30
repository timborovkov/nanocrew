import {
    ArrowDownIcon,
    ArrowLeftIcon,
    ArrowRightIcon,
    ArrowUpIcon,
    ClipboardPasteIcon,
} from 'lucide-react';
import { useRef, useState } from 'react';
import type { ReactNode, SubmitEvent } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { Textarea } from '@/components/ui/textarea';
import type { Key, OpenTerminal } from '@/lib/terminal';

const ARROWS: { key: Key; label: string; icon: ReactNode }[] = [
    { key: 'ArrowUp', label: 'Up', icon: <ArrowUpIcon /> },
    { key: 'ArrowDown', label: 'Down', icon: <ArrowDownIcon /> },
    { key: 'ArrowLeft', label: 'Left', icon: <ArrowLeftIcon /> },
    { key: 'ArrowRight', label: 'Right', icon: <ArrowRightIcon /> },
];

interface Props {
    terminal: OpenTerminal;
    /** The connection is lost, so nothing can be typed until it's back, but still copied. */
    away: boolean;
    /** The same, for good. */
    ended: boolean;
    /** Whether the next key is pressed together with Ctrl. */
    control: boolean;
    onControl: (held: boolean) => void;
}

/** The keys that a phone's keyboard doesn't have, and what only a menu there does with text. */
export default function TerminalKeys({ terminal, away, ended, control, onControl }: Props) {
    const [pasting, setPasting] = useState(false);

    return (
        <div className="border-t">
            {pasting && !ended && (
                <PasteForm
                    away={away}
                    onPaste={(text) => {
                        terminal.paste(text);
                        setPasting(false);
                    }}
                />
            )}
            <div
                role="toolbar"
                aria-label="Keys"
                className="flex items-center overflow-x-auto p-1 *:px-2"
                // The phone's keyboard stays as it is...
                onMouseDown={(event) => event.preventDefault()}
            >
                {!away && !ended && (
                    <>
                        <Button variant="ghost" onClick={() => terminal.press('Escape')}>
                            Esc
                        </Button>
                        <Button variant="ghost" onClick={() => terminal.press('Tab')}>
                            Tab
                        </Button>
                        <Button
                            variant={control ? 'default' : 'ghost'}
                            aria-pressed={control}
                            onClick={() => onControl(!control)}
                        >
                            Ctrl
                        </Button>
                        {ARROWS.map(({ key, label, icon }) => (
                            <Button
                                key={key}
                                variant="ghost"
                                size="icon"
                                aria-label={label}
                                onClick={() => terminal.press(key)}
                            >
                                {icon}
                            </Button>
                        ))}
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label="Paste"
                            aria-expanded={pasting}
                            onClick={() => setPasting(!pasting)}
                        >
                            <ClipboardPasteIcon />
                        </Button>
                    </>
                )}
                <CopyButton label="Copy what’s in sight" read={() => terminal.text()} />
            </div>
        </div>
    );
}

/** A page may not read the clipboard by itself on a plain http address, so people paste in a field. What's in
 *  it stays there while the connection is lost. */
export function PasteForm({ away, onPaste }: { away: boolean; onPaste: (text: string) => void }) {
    const field = useRef<HTMLTextAreaElement>(null);

    function send(event: SubmitEvent) {
        event.preventDefault();

        if (field.current?.value) {
            onPaste(field.current.value);
        }
    }

    return (
        <form className="flex items-end gap-2 border-b px-4 py-2" onSubmit={send}>
            <Textarea
                ref={field}
                aria-label="Text to paste"
                placeholder="Paste here first"
                className="max-h-32 min-h-10"
                autoCapitalize="off"
                autoComplete="off"
                spellCheck={false}
            />
            <Button type="submit" variant="secondary" disabled={away}>
                Paste
            </Button>
        </form>
    );
}
