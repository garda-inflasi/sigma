import 'package:flutter/material.dart';

/// Named blank page for a route whose task is not done yet.
class UnfinishedScreen extends StatelessWidget {
  const UnfinishedScreen({super.key, required this.name});

  final String name;

  @override
  Widget build(BuildContext context) => Scaffold(body: Center(child: Text(name)));
}
