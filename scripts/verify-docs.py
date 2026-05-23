#!/usr/bin/env python3
"""
Agent-Protocol Compliance Engine (Universal)

This script validates that project documentation (CLAUDE.md, GEMINI.md, etc.)
are kept in sync with implementation. It reads the local .agent-config.json
to determine which files and sections to enforce.

Usage:
  python3 compliance-engine.py              # Validate current project
  python3 compliance-engine.py --check-only # Just check, don't fail

Returns: 0 if compliant, 1 if violations found
"""

import os
import json
import sys
from datetime import datetime
from pathlib import Path


def load_config():
    """Load the local .agent-config.json from current project root"""
    config_path = ".agent-config.json"

    if not os.path.exists(config_path):
        print(f"ℹ️  No .agent-config.json found - Protocol not enabled for this project")
        return None

    try:
        with open(config_path, 'r') as f:
            return json.load(f)
    except json.JSONDecodeError as e:
        print(f"❌ Invalid JSON in .agent-config.json: {e}")
        return None


def validate_documentation(config):
    """
    Validate that all configured documentation files have been updated.

    Args:
        config: Parsed .agent-config.json dict

    Returns:
        bool: True if compliant, False if violations found
    """
    docs = config["documentation"]
    primary = docs["primary"]
    secondary = docs["secondary"]
    section_num = docs["enforceSection"]
    section_title = docs.get("enforceSectionTitle", "Implementation Status")

    today = datetime.now().strftime("%Y-%m-%d")
    all_passed = True

    files_to_check = [primary, secondary]

    print(f"🔍 Agent-Protocol Compliance Check")
    print(f"   Project: {config.get('projectName', 'Unknown')}")
    print(f"   Protocol: {config['protocolName']} v{config['protocolVersion']}")
    print(f"   Checking section {section_num} ({section_title})")
    print()

    for doc in files_to_check:
        if not os.path.exists(doc):
            print(f"   ⚠️  {doc} not found (optional)")
            continue

        try:
            with open(doc, 'r') as f:
                content = f.read()

            # Check for section header (flexible: handles emojis like "## 📊 11.")
            section_pattern = f"## {section_num}."
            has_section_marker = any(f"{section_num}." in line for line in content.split('\n') if line.startswith("##"))

            if not has_section_marker:
                print(f"   ❌ {doc}: Missing section {section_num}")
                all_passed = False
                continue

            # Check for today's date (shows recent update)
            if config["compliance"].get("requireTodayDate", True):
                if today not in content:
                    print(f"   ⚠️  {doc}: Not updated today ({today})")
                    print(f"      ➜ Update section {section_num} with today's date")
                    all_passed = False
                else:
                    print(f"   ✅ {doc}: Compliant (updated {today})")
            else:
                print(f"   ✅ {doc}: Section {section_num} found")

        except Exception as e:
            print(f"   ❌ {doc}: Error reading file: {e}")
            all_passed = False

    return all_passed


def main():
    """Main entry point"""
    check_only = "--check-only" in sys.argv

    config = load_config()
    if config is None:
        return 0  # No config = no enforcement

    print()
    is_compliant = validate_documentation(config)
    print()

    if is_compliant:
        print("✅ All documentation is compliant")
        return 0
    else:
        if not check_only:
            print("❌ COMMIT BLOCKED: Documentation not updated")
            print()
            print("Instructions:")
            print(f"  1. Check .agent-config.json for section mapping")
            print(f"  2. Update CLAUDE.md section {config['documentation']['enforceSection']}")
            print(f"  3. Update GEMINI.md section {config['documentation']['enforceSection']}")
            print(f"  4. Include today's date ({datetime.now().strftime('%Y-%m-%d')})")
            print(f"  5. Re-run: python3 scripts/verify-docs.py")
            print()
        return 1


if __name__ == "__main__":
    sys.exit(main())
