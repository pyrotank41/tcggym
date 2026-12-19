import type { Program } from "./usePrograms.ts";

export function ProgramLabel({ program }: { program: Program }) {
  return <>
    <span aria-hidden="true" className="app-logo">{Array.from(program.name.trim())[0]?.toUpperCase()}</span>
    <span className="min-w-0 break-words"><strong>{program.name}</strong>{program.maker && <small>by {program.maker}</small>}</span>
  </>;
}
