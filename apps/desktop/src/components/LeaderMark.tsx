import type { CardInfo, PackInfo } from "@tcggym/engine-client";
import { useCardArt } from "./CardFace.tsx";

const tints: Record<string, string> = {
  red: "#e0505a", blue: "#4f8ff7", purple: "#a46be8", yellow: "#e8c547", black: "#68647c",
};

/** Only the leader of a visible deck. Use its colours until the local picture is available. */
export function LeaderMark({ pack, card }: { pack: PackInfo; card?: CardInfo }) {
  const picture = useCardArt(pack, card?.id);
  const [first, second] = card?.colors.map(color => tints[color.toLowerCase()]) ?? [];
  return <span className="leader-mark" aria-hidden="true"
    style={{ backgroundImage: `linear-gradient(160deg,${first ?? "#a46be8"},${second ?? "#241d39"})` }}>
    {picture && <img src={picture} alt="" />}
  </span>;
}
