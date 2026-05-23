import { useAppStore } from '../store/index.js';

export interface CommandContext {
  args: string[];
  raw: string;
  addHistory: (entry: any) => void;
  // Add other necessary context pieces here
}

export interface SlashCommand {
  name: string;
  description: string;
  execute: (ctx: CommandContext) => Promise<void> | void;
}

class CommandRegistry {
  private commands = new Map<string, SlashCommand>();

  register(command: SlashCommand) {
    this.commands.set(command.name, command);
  }

  getCommand(name: string): SlashCommand | undefined {
    return this.commands.get(name);
  }

  list(): SlashCommand[] {
    return Array.from(this.commands.values());
  }
}

export const commandRegistry = new CommandRegistry();
