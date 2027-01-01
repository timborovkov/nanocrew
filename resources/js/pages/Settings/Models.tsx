import { Head, Link, router, usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import ChatGptSignIn from '@/components/models/ChatGptSignIn';
import ConnectionForm from '@/components/models/ConnectionForm';
import ConnectionRow from '@/components/models/ConnectionRow';
import EffortField from '@/components/models/EffortField';
import ModelJobs from '@/components/models/ModelJobs';
import ModelPicker from '@/components/models/ModelPicker';
import PictureModel from '@/components/models/PictureModel';
import SummariesField from '@/components/models/SummariesField';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import Limits from '@/components/usage/Limits';
import type { LimitsProps } from '@/components/usage/Limits';
import { MODELS_CHOICE } from '@/lib/models';
import type { Summaries } from '@/lib/models';
import { PROVIDER_IDS, PROVIDERS } from '@/lib/providers';
import { inBackground, inTurn } from '@/lib/saves';
import { orToast } from '@/lib/toasts';
import type {
    Connection,
    Effort,
    MainModel,
    PictureModel as PictureModelCard,
    Provider,
    SharedProps,
} from '@/lib/types';
import { replace } from '@/lib/focus';

interface PickedModel {
    connection_id: number;
    name: string;
}

type Specialty = 'coding' | 'writing' | 'review';

interface Props extends LimitsProps {
    connections: Connection[];
    backupModel: PickedModel | null;
    /** Without a connection, that one is gone. */
    pictureModel: PictureModelCard | null;
    /** Without those that each nano's own model does. */
    specialModels: Partial<Record<Specialty, PickedModel>>;
    summaries: Summaries;
    /** Why the last ChatGPT sign-in didn't work. */
    chatGptRefusal: string | null;
}

export default function Models({
    connections,
    backupModel,
    pictureModel,
    specialModels,
    summaries,
    chatGptRefusal,
    plans,
    keys,
    allowances,
}: Props) {
    const { mainModel } = usePage<SharedProps>().props;
    const [adding, setAdding] = useState<Provider | null>(null);
    const server = mainModel?.server;

    function stopAdding() {
        replace(
            () => setAdding(null),
            () => document.getElementById('add-provider'),
        );
    }

    return (
        <>
            <Head title="Models" />
            <Intro>What your nanos think with, and where it comes from.</Intro>
            <Jobs connections={connections} pictureModel={pictureModel} />
            <Setting
                id="main-model"
                title="Main model"
                about="Your nanos think with this, unless you give one its own model."
            >
                {mainModel?.server_is_closed && !mainModel.connection_id && (
                    <p className="mb-4 rounded-xl border bg-card p-3 text-body">
                        You need a model of your own, so connect a provider below. The server has
                        one too, but only whoever set the server up may use it. They can share it by
                        setting <code className="font-mono text-label">SHARE_SERVER_MODEL</code> to
                        true.
                    </p>
                )}
                <ModelPicker
                    label="Model"
                    url="/settings/main-model"
                    connectionId={mainModel?.connection_id ?? null}
                    model={mainModel?.connection_id ? mainModel.name : null}
                    fallback={server ? `This server’s default (${server})` : 'None'}
                />
                <div className="mt-4">
                    <EffortField
                        effort={mainModel?.effort ?? null}
                        fallback={MODELS_CHOICE}
                        hint="More effort is more careful, but slower, and uses more tokens. It changes nothing for models that can’t be told."
                        onChange={saveEffort}
                    />
                </div>
                <div className="mt-4">
                    <SummariesField summaries={summaries} />
                </div>
            </Setting>
            {connections.length > 0 && (
                <Setting
                    id="backup-model"
                    title="Backup model"
                    about="If a model still doesn’t answer after a few tries, your nanos finish what they’re doing with this one. Its provider then reads their work too."
                >
                    <ModelPicker
                        label="Model"
                        url="/settings/backup-model"
                        connectionId={backupModel?.connection_id ?? null}
                        model={backupModel?.name ?? null}
                        fallback="None"
                    />
                </Setting>
            )}
            {connections.length > 0 && <SpecialModels models={specialModels} />}
            <PictureModel model={pictureModel} connections={connections} />
            <Setting
                id="providers"
                title="Providers"
                about="Connect one with your own key, or your ChatGPT plan. Only your nanos use it."
            >
                {connections.length > 0 && (
                    <ul className="mb-3 space-y-3">
                        {connections.map((connection) => (
                            <ConnectionRow key={connection.id} connection={connection} />
                        ))}
                    </ul>
                )}
                {chatGptRefusal && (
                    <p role="alert" className="mb-3 text-body-sm text-destructive">
                        {chatGptRefusal}
                    </p>
                )}
                {adding === 'chat_gpt' ? (
                    <ChatGptSignIn onClose={stopAdding} />
                ) : adding ? (
                    <ConnectionForm key={adding} provider={adding} onClose={stopAdding} />
                ) : (
                    <AddProvider onAdd={setAdding} />
                )}
            </Setting>
            <Limits plans={plans} keys={keys} allowances={allowances} />
        </>
    );
}

/** What each model does. It takes someone who just connected a provider back up to see what that changed. */
function Jobs({ connections, pictureModel }: Pick<Props, 'connections' | 'pictureModel'>) {
    const title = useRef<HTMLHeadingElement>(null);
    const count = connections.length;
    const known = useRef(count);

    useEffect(() => {
        // Connected in another tab, it would only pull them away from what they do here...
        if (count > known.current && document.hasFocus()) {
            title.current?.scrollIntoView({ block: 'start' });
            title.current?.focus({ preventScroll: true });
        }

        known.current = count;
    }, [count]);

    if (count === 0) {
        return null;
    }

    return (
        <Setting
            id="model-jobs"
            titleRef={title}
            title="What your models do"
            about="Set from what you connect, so you only change what you want different."
        >
            <ModelJobs connections={connections} pictureModel={pictureModel} />
        </Setting>
    );
}

interface SpecialModel {
    specialty: Specialty;
    label: string;
    about: ReactNode;
}

const SPECIAL_MODELS: SpecialModel[] = [
    {
        specialty: 'coding',
        label: 'Coding',
        about: 'Writes and changes code, also for artifacts. Coding agents such as Claude Code use their own models.',
    },
    {
        specialty: 'writing',
        label: 'Writing',
        about: 'Writes what others will read, such as articles, posts and important mails.',
    },
    {
        specialty: 'review',
        label: 'Review',
        about: (
            <>
                Checks finished work, and whether a nano is done with what it keeps at. The model
                that checks actions on Auto is in{' '}
                <Link href="/settings/approvals" className="text-link hover:underline">
                    Approvals
                </Link>
                .
            </>
        ),
    },
];

/** The models that do certain work for all of someone's nanos. */
function SpecialModels({ models }: { models: Props['specialModels'] }) {
    return (
        <Setting
            id="special-models"
            title="For certain tasks"
            about="Have another model do some of the work, whichever nano it’s from. Its provider then reads that work."
        >
            <div className="space-y-5">
                {SPECIAL_MODELS.map(({ specialty, label, about }) => (
                    <div key={specialty}>
                        <ModelPicker
                            label={label}
                            url={`/settings/special-models/${specialty}`}
                            connectionId={models[specialty]?.connection_id ?? null}
                            model={models[specialty]?.name ?? null}
                            fallback="Same as the nano’s model"
                        />
                        <p className="mt-1.5 text-body-sm text-muted-foreground">{about}</p>
                    </div>
                ))}
            </div>
        </Setting>
    );
}

function saveEffort(effort: Effort | null) {
    inTurn((done) =>
        router.put(
            '/settings/effort',
            { effort },
            {
                ...inBackground,
                ...orToast,
                optimistic: ({ mainModel }) =>
                    mainModel ? { mainModel: { ...(mainModel as MainModel), effort } } : undefined,
                onFinish: done,
            },
        ),
    );
}

function AddProvider({ onAdd }: { onAdd: (provider: Provider) => void }) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger render={<Button id="add-provider" variant="outline" />}>
                <PlusIcon /> Add provider
            </DropdownMenuTrigger>
            <DropdownMenuContent className="w-60">
                {PROVIDER_IDS.map((provider) => (
                    <DropdownMenuItem key={provider} onClick={() => onAdd(provider)}>
                        {PROVIDERS[provider].name}
                    </DropdownMenuItem>
                ))}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
