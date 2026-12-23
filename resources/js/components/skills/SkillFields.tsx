import { FilePlusIcon, Trash2Icon } from 'lucide-react';
import { useId, useState } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import { telegramNote } from '@/lib/skills';
import type { SkillContents, SkillFile } from '@/lib/types';

interface Props {
    contents: SkillContents;
    errors: Partial<Record<string, string>>;
    onChange: (changed: Partial<SkillContents>) => void;
}

/** The text of a skill, to write or rewrite. */
export default function SkillFields({ contents, errors, onChange }: Props) {
    return (
        <>
            <Field
                label="Name"
                hint={
                    telegramNote(contents.name) ?? 'Type it after a / in a chat to use the skill.'
                }
                error={errors.name}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={contents.name}
                        autoComplete="off"
                        maxLength={64}
                        placeholder="weekly-report"
                        required
                        onChange={({ target }) => onChange({ name: target.value })}
                    />
                )}
            </Field>
            <Field
                label="When to use it"
                hint="All a nano sees until it loads the skill."
                error={errors.description}
            >
                {(control) => (
                    <Textarea
                        {...control}
                        value={contents.description}
                        maxLength={1024}
                        placeholder="When I ask for the weekly report"
                        required
                        onChange={({ target }) => onChange({ description: target.value })}
                    />
                )}
            </Field>
            <Field label="Steps" hint="You can use Markdown." error={errors.steps}>
                {(control) => (
                    <Textarea
                        {...control}
                        value={contents.steps}
                        maxLength={50_000}
                        required
                        className="max-h-[60vh] min-h-40"
                        onChange={({ target }) => onChange({ steps: target.value })}
                    />
                )}
            </Field>
            <FileFields
                files={contents.files}
                error={fileError(errors)}
                onChange={(files) => onChange({ files })}
            />
        </>
    );
}

function fileError(errors: Props['errors']): string | undefined {
    const name = Object.keys(errors).find((field) => field.startsWith('files'));

    return name && errors[name];
}

interface FileFieldsProps {
    files: SkillFile[];
    error?: string;
    onChange: (files: SkillFile[]) => void;
}

function FileFields({ files, error, onChange }: FileFieldsProps) {
    const id = useId();
    // Two files can have the same path while they're being written...
    const [keys, setKeys] = useState(() => files.map((_, at) => at));
    const change = (at: number, changed: Partial<SkillFile>) =>
        onChange(files.map((file, index) => (index === at ? { ...file, ...changed } : file)));

    function add() {
        setKeys([...keys, Math.max(-1, ...keys) + 1]);
        onChange([...files, { path: '', content: '' }]);
    }

    function remove(at: number) {
        setKeys(keys.toSpliced(at, 1));
        onChange(files.toSpliced(at, 1));
    }

    return (
        <fieldset className="space-y-3" aria-describedby={`${id}-note`}>
            <legend className="text-body font-medium">Files</legend>
            <p
                id={`${id}-note`}
                role={error ? 'alert' : undefined}
                className={`text-body-sm ${error ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {error ??
                    'Scripts or examples in text. A nano gets them on its computer when it loads the skill.'}
            </p>
            {files.map((file, at) => (
                <div key={keys[at]} className="space-y-2 rounded-lg border p-3">
                    <div className="flex gap-2">
                        <Input
                            aria-label={`Path of file ${at + 1}`}
                            value={file.path}
                            autoComplete="off"
                            maxLength={240}
                            placeholder="scripts/report.sh"
                            required
                            onChange={({ target }) => change(at, { path: target.value })}
                        />
                        <Button
                            variant="destructive-ghost"
                            size="icon"
                            aria-label={`Delete ${file.path || `file ${at + 1}`}`}
                            onClick={() => remove(at)}
                        >
                            <Trash2Icon />
                        </Button>
                    </div>
                    <Textarea
                        aria-label={`Text of ${file.path || `file ${at + 1}`}`}
                        value={file.content}
                        maxLength={100_000}
                        className="max-h-80 font-mono"
                        onChange={({ target }) => change(at, { content: target.value })}
                    />
                </div>
            ))}
            <Button variant="outline" size="sm" disabled={files.length >= 50} onClick={add}>
                <FilePlusIcon /> Add file
            </Button>
        </fieldset>
    );
}
