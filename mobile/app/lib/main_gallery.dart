import 'package:flutter/material.dart';

import 'ui/core/themes/app_theme.dart';
import 'ui/core/ui/gl_toast.dart';
import 'ui/gallery/widgets/gallery_screen.dart';

/// Opens the component gallery without the SDK: `make app/gallery`. Its own entry point keeps it out of every release.
void main() => runApp(
  MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: AppTheme.light,
    builder: (_, child) => ToastHost(child: child!),
    home: const GalleryScreen(),
  ),
);
