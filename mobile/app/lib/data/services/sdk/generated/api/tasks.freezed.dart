// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'tasks.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$TaskItemState {





@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TaskItemState()';
}


}

/// @nodoc
class $TaskItemStateCopyWith<$Res>  {
$TaskItemStateCopyWith(TaskItemState _, $Res Function(TaskItemState) __);
}


/// Adds pattern-matching-related methods to [TaskItemState].
extension TaskItemStatePatterns on TaskItemState {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TaskItemState_NotFilled value)?  notFilled,TResult Function( TaskItemState_Rejected value)?  rejected,TResult Function( TaskItemState_OnPhone value)?  onPhone,TResult Function( TaskItemState_PhotoPending value)?  photoPending,TResult Function( TaskItemState_OnServer value)?  onServer,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TaskItemState_NotFilled() when notFilled != null:
return notFilled(_that);case TaskItemState_Rejected() when rejected != null:
return rejected(_that);case TaskItemState_OnPhone() when onPhone != null:
return onPhone(_that);case TaskItemState_PhotoPending() when photoPending != null:
return photoPending(_that);case TaskItemState_OnServer() when onServer != null:
return onServer(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TaskItemState_NotFilled value)  notFilled,required TResult Function( TaskItemState_Rejected value)  rejected,required TResult Function( TaskItemState_OnPhone value)  onPhone,required TResult Function( TaskItemState_PhotoPending value)  photoPending,required TResult Function( TaskItemState_OnServer value)  onServer,}){
final _that = this;
switch (_that) {
case TaskItemState_NotFilled():
return notFilled(_that);case TaskItemState_Rejected():
return rejected(_that);case TaskItemState_OnPhone():
return onPhone(_that);case TaskItemState_PhotoPending():
return photoPending(_that);case TaskItemState_OnServer():
return onServer(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TaskItemState_NotFilled value)?  notFilled,TResult? Function( TaskItemState_Rejected value)?  rejected,TResult? Function( TaskItemState_OnPhone value)?  onPhone,TResult? Function( TaskItemState_PhotoPending value)?  photoPending,TResult? Function( TaskItemState_OnServer value)?  onServer,}){
final _that = this;
switch (_that) {
case TaskItemState_NotFilled() when notFilled != null:
return notFilled(_that);case TaskItemState_Rejected() when rejected != null:
return rejected(_that);case TaskItemState_OnPhone() when onPhone != null:
return onPhone(_that);case TaskItemState_PhotoPending() when photoPending != null:
return photoPending(_that);case TaskItemState_OnServer() when onServer != null:
return onServer(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  notFilled,TResult Function()?  rejected,TResult Function()?  onPhone,TResult Function()?  photoPending,TResult Function( ServerStatus field0)?  onServer,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TaskItemState_NotFilled() when notFilled != null:
return notFilled();case TaskItemState_Rejected() when rejected != null:
return rejected();case TaskItemState_OnPhone() when onPhone != null:
return onPhone();case TaskItemState_PhotoPending() when photoPending != null:
return photoPending();case TaskItemState_OnServer() when onServer != null:
return onServer(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  notFilled,required TResult Function()  rejected,required TResult Function()  onPhone,required TResult Function()  photoPending,required TResult Function( ServerStatus field0)  onServer,}) {final _that = this;
switch (_that) {
case TaskItemState_NotFilled():
return notFilled();case TaskItemState_Rejected():
return rejected();case TaskItemState_OnPhone():
return onPhone();case TaskItemState_PhotoPending():
return photoPending();case TaskItemState_OnServer():
return onServer(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  notFilled,TResult? Function()?  rejected,TResult? Function()?  onPhone,TResult? Function()?  photoPending,TResult? Function( ServerStatus field0)?  onServer,}) {final _that = this;
switch (_that) {
case TaskItemState_NotFilled() when notFilled != null:
return notFilled();case TaskItemState_Rejected() when rejected != null:
return rejected();case TaskItemState_OnPhone() when onPhone != null:
return onPhone();case TaskItemState_PhotoPending() when photoPending != null:
return photoPending();case TaskItemState_OnServer() when onServer != null:
return onServer(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class TaskItemState_NotFilled extends TaskItemState {
  const TaskItemState_NotFilled(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState_NotFilled);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TaskItemState.notFilled()';
}


}




/// @nodoc


class TaskItemState_Rejected extends TaskItemState {
  const TaskItemState_Rejected(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState_Rejected);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TaskItemState.rejected()';
}


}




/// @nodoc


class TaskItemState_OnPhone extends TaskItemState {
  const TaskItemState_OnPhone(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState_OnPhone);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TaskItemState.onPhone()';
}


}




/// @nodoc


class TaskItemState_PhotoPending extends TaskItemState {
  const TaskItemState_PhotoPending(): super._();
  






@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState_PhotoPending);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
  return 'TaskItemState.photoPending()';
}


}




/// @nodoc


class TaskItemState_OnServer extends TaskItemState {
  const TaskItemState_OnServer(this.field0): super._();
  

 final  ServerStatus field0;

/// Create a copy of TaskItemState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TaskItemState_OnServerCopyWith<TaskItemState_OnServer> get copyWith => _$TaskItemState_OnServerCopyWithImpl<TaskItemState_OnServer>(this, _$identity);



@override
bool operator ==(Object other) {
  return identical(this, other) || (other.runtimeType == runtimeType&&other is TaskItemState_OnServer&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode => Object.hash(runtimeType,field0);

@override
String toString() {
  return 'TaskItemState.onServer(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $TaskItemState_OnServerCopyWith<$Res> implements $TaskItemStateCopyWith<$Res> {
  factory $TaskItemState_OnServerCopyWith(TaskItemState_OnServer value, $Res Function(TaskItemState_OnServer) _then) = _$TaskItemState_OnServerCopyWithImpl;
@useResult
$Res call({
 ServerStatus field0
});




}
/// @nodoc
class _$TaskItemState_OnServerCopyWithImpl<$Res>
    implements $TaskItemState_OnServerCopyWith<$Res> {
  _$TaskItemState_OnServerCopyWithImpl(this._self, this._then);

  final TaskItemState_OnServer _self;
  final $Res Function(TaskItemState_OnServer) _then;

/// Create a copy of TaskItemState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(TaskItemState_OnServer(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as ServerStatus,
  ));
}


}

// dart format on
