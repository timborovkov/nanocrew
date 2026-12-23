import { fileSize } from '@/lib/files';
import { reveal } from '@/lib/reveal';
import type { SkillContents } from '@/lib/types';

const BOX =
    'max-h-96 overflow-auto rounded-lg border p-4 font-mono text-body-sm break-words whitespace-pre-wrap outline-none focus-visible:ring-3 focus-visible:ring-ring/50';

/** Everything in a skill, to the letter, with characters that can't be seen spelled out. */
export default function SkillText({ contents }: { contents: SkillContents }) {
    const { description, steps, files } = contents;

    return (
        <div className="space-y-5">
            <Part title="When to use it">
                <p className="text-body wrap-anywhere">{reveal(description)}</p>
            </Part>
            <Part title="Steps">
                {/* Nothing in it takes focus, so arrow keys need something to scroll... */}
                <pre tabIndex={0} aria-label="Steps" className={BOX}>
                    {reveal(steps)}
                </pre>
            </Part>
            {files.length > 0 && (
                <Part title={files.length === 1 ? '1 file' : `${files.length} files`}>
                    <ul className="space-y-2">
                        {files.map(({ path, content }) => (
                            <li key={path}>
                                <details>
                                    <summary className="cursor-pointer rounded-md py-1 text-body wrap-anywhere outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
                                        {reveal(path)}{' '}
                                        <span className="text-body-sm text-muted-foreground">
                                            {fileSize(new Blob([content]).size)}
                                        </span>
                                    </summary>
                                    <pre tabIndex={0} aria-label={reveal(path)} className={BOX}>
                                        {reveal(content)}
                                    </pre>
                                </details>
                            </li>
                        ))}
                    </ul>
                </Part>
            )}
        </div>
    );
}

function Part({ title, children }: { title: string; children: React.ReactNode }) {
    return (
        <section aria-label={title} className="space-y-1.5">
            <h3 className="text-body font-medium text-muted-foreground">{title}</h3>
            {children}
        </section>
    );
}
