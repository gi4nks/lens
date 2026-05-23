import React, { Component, ErrorInfo } from 'react';
import { Box, Text } from 'ink';

interface Props {
  children: React.ReactNode;
}

interface State {
  hasError: boolean;
  error: Error | null;
}

export class ErrorBoundary extends Component<Props, State> {
  state: State = { hasError: false, error: null };

  componentDidCatch(error: Error, _info: ErrorInfo) {
    this.setState({ hasError: true, error });
  }

  render() {
    if (this.state.hasError) {
      return (
        <Box flexDirection="column" padding={2}>
          <Text color="red" bold>Lens encountered an error</Text>
          <Text dimColor>Restart the app to continue.</Text>
          <Text color="red">{this.state.error?.message}</Text>
        </Box>
      );
    }
    return this.props.children as React.ReactElement;
  }
}
