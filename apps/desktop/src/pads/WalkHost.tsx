import { useConnectedProject } from "../state/connectedProject";
import { Walk } from "./Walk";
import { walkStorage } from "./walkStorage";

export const WalkHost = (props: { name: string; text: string; path: string; finish: () => void }) => {
  const connected = useConnectedProject();

  return <Walk linked name={props.name} text={props.text} storage={walkStorage(props.path)} reducedMotion={connected.reducedMotion} onFinish={props.finish} />;
};
