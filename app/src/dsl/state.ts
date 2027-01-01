import { type Brief } from "./brief";
import { type HoleAsked, type HoleCalibration, type RoundPrimitive, type SizedHole, type Sizing } from "./holes";
import { type DeclaredVariants, type FontReader, type ImportFrame, type PartReader } from "./imports";
import { type FileHost, type LoadedFile, NO_FILES } from "./modules";
import { Typeface } from "./text";
import { type SourceLocation } from "./types";

interface RunState {
  activeTreatmentSource: SourceLocation | undefined;
  declaredBrief: Brief | undefined;
  /** Whether this run stated its brief by the `brief()` call. */
  briefCalled: boolean;
  notes: { label: string; value: number | string | number[] }[];
  notesChars: number;
  notesDropped: number;
  partReader: PartReader | undefined;
  partApi: Record<string, unknown> | undefined;
  fontReader: FontReader | undefined;
  importRuns: number;
  importing: ImportFrame[];
  importCallStack: string | undefined;
  topLevelDeclared: boolean;
  askedVariant: string | undefined;
  declaredVariants: DeclaredVariants | undefined;
  fileHost: FileHost;
  fileHeader: number | undefined | null;
  loadedFiles: Map<string, LoadedFile>;
  filesRunning: string[];
  fileSources: Map<string, string>;
  holesAsked: HoleAsked[];
  holesAskedAt: Map<string, number>;
  sizings: Map<string, Sizing>;
  roundPrimitives: RoundPrimitive[];
  briefHoles: HoleCalibration | undefined;
  /** How many cuts were numbered with `mark: true`. */
  cutsMarked: number;
  /** The outermost brief's, read as the graph is built. */
  jointGapMm: number | undefined;
  seededHoles: HoleCalibration | undefined;
  tracingHoles: boolean;
  builtHoles: SizedHole[];
  builtIn: Typeface | undefined;
}

const runState: RunState = {
  activeTreatmentSource: undefined,
  declaredBrief: undefined,
  briefCalled: false,
  notes: [],
  notesChars: 0,
  notesDropped: 0,
  partReader: undefined,
  partApi: undefined,
  fontReader: undefined,
  importRuns: 0,
  importing: [],
  importCallStack: undefined,
  topLevelDeclared: false,
  askedVariant: undefined,
  declaredVariants: undefined,
  fileHost: NO_FILES,
  fileHeader: null,
  loadedFiles: new Map<string, LoadedFile>(),
  filesRunning: [],
  fileSources: new Map<string, string>(),
  holesAsked: [],
  holesAskedAt: new Map<string, number>(),
  sizings: new Map<string, Sizing>(),
  roundPrimitives: [],
  briefHoles: undefined,
  cutsMarked: 0,
  jointGapMm: undefined,
  seededHoles: undefined,
  tracingHoles: false,
  builtHoles: [],
  builtIn: undefined,
};

export { runState };
