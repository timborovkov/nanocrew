import Setting from '@/components/settings/Setting';
import ModelPicker from '@/components/models/ModelPicker';
import PlanPictures from '@/components/models/PlanPictures';
import { canMakePictures, planNeeds, wherePicturesGo } from '@/lib/picture-models';
import type { Connection, PictureModel as Model } from '@/lib/types';

interface Props {
    model: Model | null;
    connections: Connection[];
}

/** The setting for it. Without any connection, it's only there to say that the model is gone. */
export default function PictureModel(props: Props) {
    if (props.connections.length === 0 && !props.model) {
        return null;
    }

    return (
        <Setting
            id="picture-model"
            title="Pictures"
            about="The model your nanos make pictures with, and change ones you have. With none, they can’t."
        >
            <Picker {...props} />
        </Setting>
    );
}

/** Picks the model that makes pictures, and says who gets what for it. */
function Picker({ model, connections }: Props) {
    const connection = connections.find(({ id }) => id === model?.connection_id);
    const need = planNeeds(model?.need ?? null);

    if (!model && !connections.some(canMakePictures)) {
        return (
            <p className="text-body-sm text-muted-foreground">
                None of your connections can make pictures. Connect OpenAI, OpenRouter, Google
                Gemini, xAI or a ChatGPT plan below.
            </p>
        );
    }

    return (
        <div className="space-y-3">
            <ModelPicker
                label="Model"
                url="/settings/picture-model"
                groups="pictureGroups"
                connectionId={model?.connection_id ?? null}
                model={model?.name ?? null}
                fallback="None"
            />
            {need && (
                <div className="space-y-3 rounded-xl border px-4 py-3">
                    <p className="text-body">{need}</p>
                    <PlanPictures model={model} />
                </div>
            )}
            {model &&
                (connection ? (
                    <p className="text-body-sm text-muted-foreground">
                        {wherePicturesGo(connection, model.name)}
                    </p>
                ) : (
                    <p role="alert" className="rounded-xl border px-4 py-3 text-body">
                        The connection for {model.name} is gone, so your nanos can’t make pictures.
                        Pick another model, or none.
                    </p>
                ))}
        </div>
    );
}
