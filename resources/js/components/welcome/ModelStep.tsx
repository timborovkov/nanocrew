import { usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import { useState } from 'react';

import ChatGptSignIn from '@/components/models/ChatGptSignIn';
import ConnectionForm from '@/components/models/ConnectionForm';
import ConnectionRow from '@/components/models/ConnectionRow';
import ModelPicker from '@/components/models/ModelPicker';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import TryModel from '@/components/welcome/TryModel';
import WelcomeStep from '@/components/welcome/WelcomeStep';
import { hasModel } from '@/lib/models';
import { PROVIDER_IDS, PROVIDERS } from '@/lib/providers';
import type { WelcomeProps } from '@/lib/setup';
import type { Connection, MainModel, Provider, SharedProps } from '@/lib/types';
import { replace } from '@/lib/focus';

/** Connects a model, and shows that it answers. */
export default function ModelStep(props: WelcomeProps) {
    const { step, steps, connections, chatGptRefusal, modelAnswered } = props;
    const { mainModel } = usePage<SharedProps>().props;
    // Until there's a model, connecting one is all there is to do...
    const hasAny = hasModel(mainModel) || connections.length > 0;
    const [isAdding, setAdding] = useState(false);

    return (
        <WelcomeStep
            step={step}
            steps={steps}
            title="Connect a model"
            about={<About mainModel={mainModel} />}
            done={modelAnswered !== null && !isAdding}
            skip={hasModel(mainModel) ? 'Continue without trying' : undefined}
        >
            <div className="space-y-6">
                {connections.length > 0 && (
                    <ul className="space-y-3">
                        {connections.map((connection) => (
                            <ConnectionRow key={connection.id} connection={connection} />
                        ))}
                    </ul>
                )}
                <Problem text={chatGptRefusal ?? undefined} />
                {isAdding || !hasAny ? (
                    <AddProvider onClose={hasAny ? () => setAdding(false) : undefined} />
                ) : (
                    <>
                        {mainModel && (
                            <MainModelChoice
                                mainModel={mainModel}
                                connections={connections}
                                answered={modelAnswered}
                            />
                        )}
                        <Button size="lg" variant="outline" onClick={() => setAdding(true)}>
                            {connections.length > 0 ? 'Connect another' : 'Connect my own'}
                        </Button>
                    </>
                )}
            </div>
        </WelcomeStep>
    );
}

interface ChoiceProps {
    mainModel: MainModel;
    connections: Connection[];
    answered: string | null;
}

function MainModelChoice({ mainModel, connections, answered }: ChoiceProps) {
    const { connection_id, name, server } = mainModel;

    return (
        <>
            {connections.length > 0 && (
                <ModelPicker
                    label="Model your nanos think with"
                    url="/settings/main-model"
                    connectionId={connection_id}
                    model={connection_id ? name : null}
                    fallback={server ? `This server’s default (${server})` : 'Choose a model'}
                />
            )}
            {hasModel(mainModel) && (
                <TryModel
                    // What went wrong with one says nothing about the next...
                    key={`${connection_id}:${name}`}
                    mainModel={mainModel}
                    connections={connections}
                    answered={answered}
                />
            )}
        </>
    );
}

/** Picks a provider and connects it. `onClose` is for whoever can do without. */
function AddProvider({ onClose }: { onClose?: () => void }) {
    const [provider, setProvider] = useState<Provider | null>(null);
    const close = () =>
        replace(
            () => {
                setProvider(null);
                onClose?.();
            },
            () => document.getElementById(`provider-${provider}`),
        );

    if (provider === 'chat_gpt') {
        return <ChatGptSignIn onClose={close} />;
    }

    if (provider) {
        return <ConnectionForm provider={provider} onClose={close} />;
    }

    return (
        <div className="space-y-3">
            <ProviderList onPick={setProvider} />
            {onClose && (
                <Button variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            )}
        </div>
    );
}

function About({ mainModel }: { mainModel: MainModel | null }) {
    if (mainModel?.server && !mainModel.connection_id) {
        return (
            <p>
                This server comes with a model, {mainModel.server}, so your nanos can think already.
                Try it, or connect one of your own.
            </p>
        );
    }

    return (
        <p>
            Nanos think with a model from a provider you choose. That provider gets what your nanos
            read and write to do their work. Only your nanos use what you connect.
            {mainModel?.server_is_closed &&
                ' This server has a model too, but only for whoever set it up.'}
        </p>
    );
}

function ProviderList({ onPick }: { onPick: (provider: Provider) => void }) {
    return (
        <ul aria-label="Providers" className="divide-y overflow-hidden rounded-xl border">
            {PROVIDER_IDS.map((provider) => (
                <li key={provider}>
                    <button
                        id={`provider-${provider}`}
                        type="button"
                        className="flex w-full items-center gap-3 px-4 py-3 text-left outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                        onClick={() => onPick(provider)}
                    >
                        <span className="min-w-0 flex-1">
                            <span className="block text-body font-medium">
                                {PROVIDERS[provider].name}
                            </span>
                            <span className="block text-body-sm text-muted-foreground">
                                {PROVIDERS[provider].about}
                            </span>
                        </span>
                        <ChevronRightIcon className="size-4 shrink-0 text-muted-foreground" />
                    </button>
                </li>
            ))}
        </ul>
    );
}
